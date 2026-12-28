//! Local HTTP service. It never talks to Claude; Claude talks to it.

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use spawn_databuilder::engine::Engine;
use spawn_databuilder::out::{self, Format};
use spawn_databuilder::spec::Spec;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;

type Reply = Result<Json<Value>, (StatusCode, Json<Value>)>;

fn bad(errors: Vec<String>) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "errors": errors })))
}

#[derive(Deserialize)]
struct Job {
    #[serde(default)]
    spec: Value,
    /// Read the spec from this file instead of sending it inline.
    spec_path: Option<PathBuf>,
    /// Leave CREATE TABLE out of data.sql.
    #[serde(default)]
    data_only: bool,
    #[serde(default)]
    out_dir: PathBuf,
    #[serde(default)]
    formats: Vec<String>,
    scale: Option<f64>,
    /// Approximate JSONL size to reach; overrides scale.
    target_mb: Option<f64>,
    #[serde(default)]
    sqlite_path: PathBuf,
}

/// CPU work off the async threads; panics become a 500 instead of a dead connection.
async fn blocking(f: impl FnOnce() -> Result<Value, Vec<String>> + Send + 'static) -> Reply {
    match tokio::task::spawn_blocking(f).await {
        Ok(r) => r.map(Json).map_err(bad),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "errors": [e.to_string()] })))),
    }
}

fn spec(job: &Job) -> Result<Spec, Vec<String>> {
    let Some(path) = &job.spec_path else { return Spec::from_value(job.spec.clone()) };
    let text = std::fs::read_to_string(path).map_err(|e| vec![format!("spec_path: {e}")])?;
    Spec::from_value(serde_json::from_str(&text).map_err(|e| vec![format!("spec_path: {e}")])?)
}

fn engine(job: &Job) -> Result<Engine, Vec<String>> {
    let spec = spec(job)?;
    let scale = job.scale.unwrap_or(1.0);
    if !(scale > 0.0 && scale.is_finite()) {
        return Err(vec!["scale must be > 0".into()]);
    }
    let Some(mb) = job.target_mb else { return Engine::new(spec, scale).map_err(|e| vec![e]) };
    let base = Engine::new(spec.clone(), 1.0).map_err(|e| vec![e])?;
    let bytes = out::bytes_at_scale_one(&base).max(1.0);
    Engine::new(spec, mb * 1024.0 * 1024.0 / bytes).map_err(|e| vec![e])
}

async fn health() -> Json<Value> {
    Json(json!({ "name": "spawn-databuilder", "version": env!("CARGO_PKG_VERSION") }))
}

async fn primitives() -> &'static str {
    include_str!("../docs/SPEC.md")
}

async fn check_spec(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let e = engine(&job)?;
        let slots: serde_json::Map<String, Value> = e.spec.tables.iter().zip(&e.slots).map(|(t, n)| (t.name.clone(), (*n).into())).collect();
        Ok(json!({ "ok": true, "max_rows": slots, "jsonl_mb_estimate": (out::bytes_at_scale_one(&e) / 1048576.0 * 10.0).round() / 10.0 }))
    })
    .await
}

async fn generate(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let formats = if job.formats.is_empty() { vec!["jsonl".to_string()] } else { job.formats.clone() };
        let formats = formats.iter().map(|f| Format::parse(f)).collect::<Result<Vec<_>, _>>().map_err(|e| vec![e])?;
        out::generate(&engine(&job)?, &job.out_dir, &formats, job.data_only).map_err(|e| vec![e])
    })
    .await
}

async fn validate(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let spec = spec(&job)?;
        spawn_databuilder::check::validate(&spec, &job.out_dir).map_err(|e| vec![e])
    })
    .await
}

async fn load(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let spec = spec(&job)?;
        let e = Engine::new(spec, 1.0).map_err(|e| vec![e])?;
        out::load_sqlite(&e, &job.out_dir, &job.sqlite_path).map_err(|e| vec![e])
    })
    .await
}

/// A web page must not be able to drive the service: reject foreign Host (DNS rebinding) and
/// any browser Origin. POSTs also require a JSON content type via the extractor.
async fn local_only(req: Request, next: Next) -> Response {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |h| h.0);
    if !["127.0.0.1", "localhost"].contains(&host) || req.headers().contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "local clients only").into_response();
    }
    next.run(req).await
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("SPAWN_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7878);
    let (stop, mut stopped) = tokio::sync::mpsc::channel::<()>(1);
    let app = Router::new()
        .route("/health", get(health))
        .route("/primitives", get(primitives))
        .route("/spec/check", post(check_spec))
        .route("/generate", post(generate))
        .route("/validate", post(validate))
        .route("/load", post(load))
        .route("/shutdown", post(move |Json(_): Json<Value>| async move {
            let _ = stop.send(()).await;
            "bye"
        }))
        .layer(DefaultBodyLimit::max(16 << 20))
        .layer(middleware::from_fn(local_only));
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };
    println!("spawn-databuilder {} on http://127.0.0.1:{port}", env!("CARGO_PKG_VERSION"));
    if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(async move {
        stopped.recv().await;
    })
    .await
    {
        eprintln!("{e}");
    }
}
