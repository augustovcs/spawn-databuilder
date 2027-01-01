//! Local HTTP service. It never talks to Claude; Claude talks to it.

use axum::extract::{DefaultBodyLimit, Query, Request};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use spawn_databuilder::engine::Engine;
use spawn_databuilder::out::{self, Format};
use spawn_databuilder::plan::{self, Size};
use spawn_databuilder::runs;
use spawn_databuilder::spec::Spec;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

mod approve;
mod download;
mod ui;

/// High and unusual on purpose; the next ones are tried when it is taken.
const BASE_PORT: u16 = 47613;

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
    /// Approximate JSONL size to reach.
    target_mb: Option<f64>,
    target_gb: Option<f64>,
    /// Approximate total rows across all tables.
    target_rows: Option<u64>,
    /// Token from /plan, sent only after the user agreed to the size.
    confirm: Option<String>,
    /// Shown in the request selector of the panel.
    title: Option<String>,
    source: Option<Source>,
    /// false keeps benchmark runs out of the history.
    record: Option<bool>,
    #[serde(default)]
    sqlite_path: PathBuf,
}

/// What the user gave as input, shown next to the result.
#[derive(Deserialize)]
struct Source {
    /// openapi, swagger, docs, json, sql, graphql, chat...
    kind: String,
    text: Option<String>,
    path: Option<PathBuf>,
}

const SOURCE_LIMIT: usize = 200_000;

fn source(job: &Job) -> Result<Value, Vec<String>> {
    let Some(s) = &job.source else { return Ok(json!({"kind": "unspecified", "text": null})) };
    let mut text = match (&s.text, &s.path) {
        (Some(t), _) => Some(t.clone()),
        (None, Some(p)) => Some(std::fs::read_to_string(p).map_err(|e| vec![format!("source.path: {e}")])?),
        (None, None) => None,
    };
    if let Some(t) = text.as_mut().filter(|t| t.len() > SOURCE_LIMIT) {
        let end = (0..=SOURCE_LIMIT).rev().find(|i| t.is_char_boundary(*i)).unwrap_or(0);
        t.truncate(end);
        t.push_str("\n[truncated]");
    }
    Ok(json!({"kind": s.kind, "text": text}))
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
    let size = Size { scale: job.scale, target_mb: job.target_mb, target_gb: job.target_gb, target_rows: job.target_rows };
    plan::sized(spec(job)?, &size).map_err(|e| vec![e])
}

async fn health() -> Json<Value> {
    Json(json!({ "name": "spawn-databuilder", "version": env!("CARGO_PKG_VERSION"), "approval": approve::MODE }))
}

async fn primitives() -> &'static str {
    include_str!("../docs/SPEC.md")
}

/// Plans by confirm token, so the approval window opens at once instead of pricing the size again.
static PLANS: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

/// Checks the spec and prices the requested size. Also served as /spec/check.
async fn plan_job(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let mut plan = plan::plan(&engine(&job)?);
        plan["ok"] = true.into();
        if let (Some(token), Ok(mut plans)) = (plan["confirm"].as_str(), PLANS.lock()) {
            plans.insert(token.to_string(), plan.clone());
        }
        Ok(plan)
    })
    .await
}

/// Refuses to write anything until the caller repeats the token of this exact schema and size.
async fn generate(Json(job): Json<Job>) -> Response {
    let reply = tokio::task::spawn_blocking(move || -> Result<Value, (StatusCode, Value)> {
        let bad = |e: Vec<String>| (StatusCode::BAD_REQUEST, json!({ "errors": e }));
        let formats = if job.formats.is_empty() { vec!["jsonl".to_string()] } else { job.formats.clone() };
        let formats = formats.iter().map(|f| Format::parse(f)).collect::<Result<Vec<_>, _>>().map_err(|e| bad(vec![e]))?;
        let e = engine(&job).map_err(bad)?;
        if job.confirm.as_deref() != Some(plan::confirm_token(&e).as_str()) {
            let mut body = plan::plan(&e);
            body["errors"] = json!(["size not confirmed: show this plan to the user, wait for a yes, then send confirm"]);
            return Err((StatusCode::CONFLICT, body));
        }
        let source = source(&job).map_err(bad)?;
        let known = PLANS.lock().ok().and_then(|p| p.get(&plan::confirm_token(&e)).cloned());
        let size = known.unwrap_or_else(|| plan::plan(&e));
        let question = format!(
            "Spawn wants to generate data.\n\n{} rows in {} tables, about {} MB as JSONL\nTables: {}\nFolder: {}\n\nGenerate?",
            size["total_rows"],
            e.spec.tables.len(),
            size["jsonl_mb"],
            e.spec.tables.iter().map(|t| t.name.as_str()).take(8).collect::<Vec<_>>().join(", "),
            job.out_dir.display(),
        );
        match approve::approve(&question) {
            Ok(true) => {}
            Ok(false) => return Err((StatusCode::FORBIDDEN, json!({"errors": ["the user said no in the approval window; stop and do not call again unless the user asks"]}))),
            Err(x) => return Err((StatusCode::CONFLICT, json!({ "errors": [x] }))),
        }
        let mut receipt = out::generate(&e, &job.out_dir, &formats, job.data_only).map_err(|e| bad(vec![e]))?;
        if job.record != Some(false) {
            let spec = serde_json::to_value(&e.spec).map_err(|x| bad(vec![x.to_string()]))?;
            let title = job.title.clone().unwrap_or_else(|| e.spec.tables.iter().map(|t| t.name.as_str()).take(4).collect::<Vec<_>>().join(", "));
            let run = json!({
                "title": title, "source": source, "spec": spec, "receipt": receipt.clone(), "profile": plan::profile(&e),
                "out_dir": job.out_dir,
                "request": {"formats": job.formats, "scale": job.scale, "target_mb": job.target_mb, "target_gb": job.target_gb,
                            "target_rows": job.target_rows, "data_only": job.data_only},
            });
            match runs::record(run) {
                Ok(id) => receipt["page"] = format!("/graph?run={id}").into(),
                Err(x) => eprintln!("history: {x}"),
            }
        }
        Ok(receipt)
    })
    .await;
    match reply {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err((code, body))) => (code, Json(body)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "errors": [e.to_string()] }))).into_response(),
    }
}

async fn validate(Json(job): Json<Job>) -> Reply {
    blocking(move || {
        let spec = spec(&job)?;
        let report = spawn_databuilder::check::validate(&spec, &job.out_dir).map_err(|e| vec![e])?;
        runs::attach_validation(&job.out_dir.to_string_lossy(), &report);
        Ok(report)
    })
    .await
}

async fn graph_page(Query(q): Query<HashMap<String, String>>) -> Html<String> {
    Html(ui::graph(&runs::runs(), &q).into_string())
}

async fn benchmark_page(Query(q): Query<HashMap<String, String>>) -> Html<String> {
    Html(ui::benchmark(&runs::benchmarks(), &q).into_string())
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
    let asked: Option<u16> = std::env::var("SPAWN_PORT").ok().and_then(|p| p.parse().ok());
    let (stop, mut stopped) = tokio::sync::mpsc::channel::<()>(1);
    let app = Router::new()
        .route("/health", get(health))
        .route("/primitives", get(primitives))
        .route("/", get(|| async { Redirect::temporary("/graph") }))
        .route("/graph", get(graph_page))
        .route("/benchmark", get(benchmark_page))
        .route("/download", get(download::download))
        .route("/plan", post(plan_job))
        .route("/spec/check", post(plan_job))
        .route("/generate", post(generate))
        .route("/validate", post(validate))
        .route("/load", post(load))
        .route("/shutdown", post(move |Json(_): Json<Value>| async move {
            let _ = stop.send(()).await;
            "bye"
        }))
        .layer(DefaultBodyLimit::max(16 << 20))
        .layer(middleware::from_fn(local_only));
    let ports = asked.map_or(BASE_PORT..BASE_PORT + 20, |p| p..p + 1);
    let mut listener = None;
    for port in ports.clone() {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            listener = Some((port, l));
            break;
        }
    }
    let Some((port, listener)) = listener else {
        eprintln!("no free port in 127.0.0.1:{}..{}", ports.start, ports.end);
        std::process::exit(1);
    };
    // the scripts read the chosen port from here
    let home = runs::home();
    if let Err(e) = std::fs::create_dir_all(&home).and_then(|_| std::fs::write(home.join("port"), port.to_string())) {
        eprintln!("cannot write the port file: {e}");
    }
    println!("spawn-databuilder {} on http://127.0.0.1:{port}", env!("CARGO_PKG_VERSION"));
    if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(async move {
        stopped.recv().await;
    })
    .await
    {
        eprintln!("{e}");
    }
}
