//! Downloads of a request's files. Only files the request itself wrote are served, and nothing is
//! generated here.

use axum::body::Body;
use axum::extract::Query;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use spawn_databuilder::runs;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use zip::write::SimpleFileOptions;

/// (name, bytes) of the request's files that are still on disk and unchanged.
pub fn files(run: &Value) -> Vec<(String, u64)> {
    let Some(dir) = run["out_dir"].as_str().map(Path::new) else { return vec![] };
    let safe = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    run["receipt"]["files"].as_object().map_or(vec![], |m| {
        m.iter()
            .filter_map(|(name, size)| Some((name, size.as_u64().filter(|s| *s > 0)?)))
            // a size that differs means a later run overwrote the file
            .filter(|(name, size)| safe(name) && std::fs::metadata(dir.join(name)).is_ok_and(|f| f.is_file() && f.len() == *size))
            .map(|(name, size)| (name.clone(), size))
            .collect()
    })
}

struct Chunks(mpsc::Receiver<io::Result<Vec<u8>>>);

impl futures_core::Stream for Chunks {
    type Item = io::Result<Vec<u8>>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

struct Pipe(mpsc::Sender<io::Result<Vec<u8>>>);

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.blocking_send(Ok(buf.to_vec())).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Streams what `write` produces, so a multi-GB download never sits in memory.
fn stream(write: impl FnOnce(&mut BufWriter<Pipe>) -> io::Result<()> + Send + 'static) -> Body {
    let (tx, rx) = mpsc::channel(8);
    tokio::task::spawn_blocking(move || {
        let mut out = BufWriter::with_capacity(1 << 16, Pipe(tx.clone()));
        if let Err(e) = write(&mut out).and_then(|_| out.flush()) {
            // an error in the stream fails the download instead of leaving a short file
            let _ = tx.blocking_send(Err(e));
        }
    });
    Body::from_stream(Chunks(rx))
}

fn zip_all(out: &mut BufWriter<Pipe>, dir: &Path, names: Vec<(String, u64)>, spec: String) -> io::Result<()> {
    let mut zip = zip::ZipWriter::new_stream(out);
    for (name, size) in names {
        zip.start_file(name.as_str(), SimpleFileOptions::default().large_file(size >= u32::MAX as u64))?;
        io::copy(&mut File::open(dir.join(&name))?, &mut zip)?;
    }
    zip.start_file("spec.json", SimpleFileOptions::default())?;
    zip.write_all(spec.as_bytes())?;
    zip.finish()?;
    Ok(())
}

pub async fn download(Query(q): Query<HashMap<String, String>>) -> Response {
    let missing = || (StatusCode::NOT_FOUND, "no such file for this request").into_response();
    let (Some(id), Some(file)) = (q.get("run"), q.get("file")) else { return missing() };
    let Some(run) = runs::runs().into_iter().find(|r| r["id"] == id.as_str()) else { return missing() };
    let dir = run["out_dir"].as_str().unwrap_or_default().to_string();
    let names = files(&run);
    let spec = serde_json::to_string_pretty(&run["spec"]).unwrap_or_default();

    let (name, body) = if file == "spec.json" {
        ("spec.json".to_string(), Body::from(spec))
    } else if file == "all.zip" {
        (format!("spawn-{}.zip", run["id"].as_str().unwrap_or("data")), stream(move |out| zip_all(out, Path::new(&dir), names, spec)))
    } else if names.iter().any(|(n, _)| n == file) {
        let path = Path::new(&dir).join(file);
        (file.clone(), stream(move |out| io::copy(&mut File::open(path)?, out).map(|_| ())))
    } else {
        return missing();
    };
    ([(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], body).into_response()
}
