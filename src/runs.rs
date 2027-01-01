//! History of requests (~/.spawn/runs) and published benchmarks (~/.spawn/benchmarks).

use serde_json::Value;
use std::fs;
use std::path::PathBuf;

pub fn home() -> PathBuf {
    if let Some(p) = std::env::var_os("SPAWN_HOME") {
        return p.into();
    }
    let base = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_else(|| ".".into());
    PathBuf::from(base).join(".spawn")
}

fn read_all(folder: &str) -> Vec<Value> {
    let Ok(entries) = fs::read_dir(home().join(folder)) else { return vec![] };
    let mut out: Vec<Value> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    // newest first; ids and dates both sort as text
    out.sort_by(|a, b| (b["date"].as_str(), b["id"].as_str()).cmp(&(a["date"].as_str(), a["id"].as_str())));
    out
}

pub fn runs() -> Vec<Value> {
    read_all("runs")
}

pub fn benchmarks() -> Vec<Value> {
    read_all("benchmarks")
}

fn save(run: &Value) -> Result<(), String> {
    let folder = home().join("runs");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let id = run["id"].as_str().ok_or("run without id")?;
    fs::write(folder.join(format!("{id}.json")), run.to_string()).map_err(|e| e.to_string())
}

/// Stores a finished request and returns its id.
pub fn record(mut run: Value) -> Result<String, String> {
    let now = chrono::Local::now();
    let id = now.format("%Y%m%d-%H%M%S-%3f").to_string();
    run["id"] = id.clone().into();
    run["date"] = now.format("%Y-%m-%d %H:%M").to_string().into();
    save(&run)?;
    Ok(id)
}

/// Attaches a validation report to the latest request written to `out_dir`.
pub fn attach_validation(out_dir: &str, report: &Value) {
    if let Some(mut run) = runs().into_iter().find(|r| r["out_dir"] == out_dir) {
        run["validation"] = report.clone();
        if let Err(e) = save(&run) {
            eprintln!("history: {e}");
        }
    }
}
