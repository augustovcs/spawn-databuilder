//! Streaming writers. Chunks are built in parallel and written in order.

use crate::engine::{as_time, Engine, Rng, FAULT};
use crate::spec::{Kind, Table};
use rayon::prelude::*;
use rusqlite::{params_from_iter, types::Value as Sql, Connection};
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

const CHUNK: u64 = 5_000;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Jsonl,
    Sqlite,
    Postgres,
}

impl Format {
    pub fn parse(s: &str) -> Result<Format, String> {
        match s {
            "jsonl" => Ok(Format::Jsonl),
            "sqlite" => Ok(Format::Sqlite),
            "postgres" => Ok(Format::Postgres),
            _ => Err(format!("unknown format '{s}' (jsonl, sqlite, postgres)")),
        }
    }
}

struct Fault {
    field: Option<usize>,
    kind: &'static str,
}

struct Row {
    values: Vec<Value>,
    faults: Vec<Fault>,
}

/// Row as emitted, with injected faults applied. None if the slot is empty.
fn row(e: &Engine, t: usize, slot: u64) -> Option<Row> {
    if !e.exists(t, slot) {
        return None;
    }
    let table = &e.spec.tables[t];
    let mut values: Vec<Value> = (0..table.fields.len()).map(|f| e.value(t, slot, f)).collect();
    let fx = &e.spec.faults;
    let mut faults = vec![];
    let mut r = Rng::new(&[e.spec.seed, t as u64, slot, FAULT]);
    if fx.null_rate > 0.0 || fx.disorder_rate > 0.0 {
        for (i, field) in table.fields.iter().enumerate() {
            // keys stay intact: dirty data must not look like a broken generator
            if matches!(field.kind, Kind::Id { .. } | Kind::Serial | Kind::Ref { .. }) || values[i].is_null() {
                continue;
            }
            if r.f64() < fx.null_rate {
                values[i] = Value::Null;
                faults.push(Fault { field: Some(i), kind: "null" });
            } else if let Kind::After { from, .. } = &field.kind {
                if r.f64() < fx.disorder_rate {
                    if let Some(base) = as_time(&e.path(t, slot, from)) {
                        let early = base - 1 - r.below(86_400 * 30) as i64;
                        values[i] = if values[i].is_string() { crate::engine::iso(early) } else { Value::from(early) };
                        faults.push(Fault { field: Some(i), kind: "disorder" });
                    }
                }
            }
        }
    }
    if r.f64() < fx.duplicate_rate {
        faults.push(Fault { field: None, kind: "duplicate" });
    }
    Some(Row { values, faults })
}

fn json_line(table: &Table, values: &[Value], out: &mut String) {
    let mut obj = Map::new();
    for (f, v) in table.fields.iter().zip(values).filter(|(f, _)| !f.hidden) {
        // "a.b" nests as {"a":{"b":..}}
        let mut parts: Vec<&str> = f.name.split('.').collect();
        let last = parts.pop().unwrap();
        let mut at = &mut obj;
        for p in parts {
            let slot = at.entry(p).or_insert_with(|| Value::Object(Map::new()));
            if !slot.is_object() {
                *slot = Value::Object(Map::new());
            }
            at = slot.as_object_mut().unwrap();
        }
        at.insert(last.into(), v.clone());
    }
    let _ = writeln!(out, "{}", Value::Object(obj));
}

fn copy_line(table: &Table, values: &[Value], out: &mut String) {
    for (i, (_, v)) in table.fields.iter().zip(values).filter(|(f, _)| !f.hidden).enumerate() {
        if i > 0 {
            out.push('\t');
        }
        let text;
        let s = match v {
            Value::Null => {
                out.push_str("\\N");
                continue;
            }
            Value::String(s) => s.as_str(),
            other => {
                text = other.to_string();
                &text
            }
        };
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\0' => {}
                c => out.push(c),
            }
        }
    }
    out.push('\n');
}

pub fn sql_value(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(*b as i64),
        Value::Number(n) => n.as_i64().map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

/// (sqlite type, postgres type)
fn column_type(e: &Engine, t: usize, f: usize) -> (&'static str, &'static str) {
    fn of(e: &Engine, t: usize, kind: &Kind) -> (&'static str, &'static str) {
        let path = |p: &str| {
            let (t, f) = *e.spec.resolve(t, p).and_then(|h| h.last().copied()).as_ref().expect("checked");
            column_type(e, t, f)
        };
        let value = |v: &Value| match v {
            Value::Bool(_) => ("INTEGER", "boolean"),
            Value::Number(n) if n.is_i64() => ("INTEGER", "bigint"),
            Value::Number(_) => ("REAL", "double precision"),
            Value::String(_) => ("TEXT", "text"),
            _ => ("TEXT", "jsonb"),
        };
        match kind {
            Kind::Serial | Kind::Int { .. } => ("INTEGER", "bigint"),
            Kind::Float { .. } => ("REAL", "double precision"),
            Kind::Bool { .. } => ("INTEGER", "boolean"),
            Kind::Const { value: v } => value(v),
            Kind::Choice { values, .. } => {
                let first = value(&values[0]);
                if values.iter().all(|v| value(v) == first) { first } else { ("TEXT", "text") }
            }
            Kind::Timestamp { iso, .. } => if *iso { ("TEXT", "timestamptz") } else { ("INTEGER", "bigint") },
            Kind::After { from, .. } | Kind::Sequence { from, .. } | Kind::Copy { from } => path(from),
            Kind::Share { of: p, .. } => path(p),
            Kind::Map { values, .. } => {
                let mut types = values.values().map(value);
                let first = types.next().unwrap_or(("TEXT", "text"));
                if types.all(|t| t == first) { first } else { ("TEXT", "text") }
            }
            Kind::Ref { table, .. } => {
                let p = e.spec.table(table).expect("checked");
                column_type(e, p, e.spec.tables[p].pk().expect("checked"))
            }
            Kind::Calc { args, .. } => {
                let real = args.iter().any(|a| match a {
                    Value::String(p) => path(p).0 == "REAL",
                    v => !v.is_i64(),
                });
                if real { ("REAL", "double precision") } else { ("INTEGER", "bigint") }
            }
            Kind::List { .. } => ("TEXT", "jsonb"),
            Kind::Switch { cases, .. } => cases.values().next().map_or(("TEXT", "text"), |p| path(p)),
            Kind::Count { .. } => ("INTEGER", "bigint"),
            Kind::Rollup { field, .. } => path(field),
            Kind::Sum { table, field, .. } => {
                let c = e.spec.table(table).expect("checked");
                column_type(e, c, e.spec.tables[c].field(field).expect("checked"))
            }
            Kind::Lookup { table, take, .. } => {
                let c = e.spec.table(table).expect("checked");
                column_type(e, c, e.spec.tables[c].field(take).expect("checked"))
            }
            _ => ("TEXT", "text"),
        }
    }
    of(e, t, &e.spec.tables[t].fields[f].kind)
}

fn create_table(e: &Engine, t: usize, postgres: bool) -> String {
    let table = &e.spec.tables[t];
    let cols: Vec<String> = table.fields.iter().enumerate().filter(|(_, field)| !field.hidden).map(|(f, field)| {
        let ty = column_type(e, t, f);
        let pk = if Some(f) == table.pk() && e.spec.faults.duplicate_rate == 0.0 { " PRIMARY KEY" } else { "" };
        format!("\"{}\" {}{pk}", field.name, if postgres { ty.1 } else { ty.0 })
    }).collect();
    format!("CREATE TABLE \"{}\" ({});", table.name, cols.join(", "))
}

#[derive(Default)]
struct Chunk {
    json: String,
    copy: String,
    rows: Vec<Vec<Sql>>,
    faults: String,
    count: u64,
}

fn chunk(e: &Engine, t: usize, range: std::ops::Range<u64>, formats: &[Format]) -> Chunk {
    let table = &e.spec.tables[t];
    let mut c = Chunk::default();
    for slot in range {
        let Some(r) = row(e, t, slot) else { continue };
        let times = if r.faults.iter().any(|f| f.kind == "duplicate") { 2 } else { 1 };
        for _ in 0..times {
            c.count += 1;
            for f in formats {
                match f {
                    Format::Jsonl => json_line(table, &r.values, &mut c.json),
                    Format::Postgres => copy_line(table, &r.values, &mut c.copy),
                    Format::Sqlite => c.rows.push(table.fields.iter().zip(&r.values).filter(|(f, _)| !f.hidden).map(|(_, v)| sql_value(v)).collect()),
                }
            }
        }
        for f in &r.faults {
            let id = &r.values[table.pk().expect("checked")];
            let _ = writeln!(c.faults, "{}", json!({"table": table.name, "id": id, "field": f.field.map(|i| &table.fields[i].name), "kind": f.kind}));
        }
    }
    c
}

/// Rows of a slot range as JSONL text, and how many there are. Used for estimates and previews.
pub fn json_rows(e: &Engine, t: usize, range: std::ops::Range<u64>) -> (String, u64) {
    let c = chunk(e, t, range, &[Format::Jsonl]);
    (c.json, c.count)
}

/// Tables ordered parents first.
pub fn order(e: &Engine) -> Vec<usize> {
    fn visit(e: &Engine, t: usize, seen: &mut Vec<bool>, out: &mut Vec<usize>) {
        if std::mem::replace(&mut seen[t], true) {
            return;
        }
        for f in &e.spec.tables[t].fields {
            let mut kind = &f.kind;
            while let Kind::List { of, .. } = kind {
                kind = of;
            }
            // a looked-up key is a foreign key too, so its table is written first
            if let Kind::Ref { table, .. } | Kind::Lookup { table, .. } = kind {
                visit(e, e.spec.table(table).expect("checked"), seen, out);
            }
        }
        out.push(t);
    }
    let mut seen = vec![false; e.spec.tables.len()];
    let mut out = vec![];
    for t in 0..e.spec.tables.len() {
        visit(e, t, &mut seen, &mut out);
    }
    out
}

const RECEIPT: &str = "receipt.json";

/// Refuses to write over anything this service did not create.
fn prepare_dir(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err("out_dir must be an absolute path".into());
    }
    if dir.exists() {
        let ours = dir.join(RECEIPT).exists();
        let empty = fs::read_dir(dir).map_err(|e| e.to_string())?.next().is_none();
        if !ours && !empty {
            return Err("out_dir is not empty and was not created by spawn-databuilder".into());
        }
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())
}

pub fn generate(e: &Engine, dir: &Path, formats: &[Format], data_only: bool) -> Result<Value, String> {
    prepare_dir(dir)?;
    let started = std::time::Instant::now();
    e.prepare(&order(e));
    let io = |e: std::io::Error| e.to_string();
    let db = |e: rusqlite::Error| e.to_string();
    let has = |f| formats.contains(&f);
    // remove leftovers of a previous run so the folder matches this one
    for t in &e.spec.tables {
        let _ = fs::remove_file(dir.join(format!("{}.jsonl", t.name)));
    }
    for name in ["data.sqlite", "data.sql", "faults.jsonl", RECEIPT] {
        let _ = fs::remove_file(dir.join(name));
    }
    // written first so a failed run can still be overwritten
    fs::write(dir.join(RECEIPT), "{\"status\":\"running\"}").map_err(io)?;

    let open = |p: PathBuf| File::create(p).map(|f| BufWriter::with_capacity(1 << 20, f)).map_err(io);
    let mut conn = if has(Format::Sqlite) {
        let c = Connection::open(dir.join("data.sqlite")).map_err(db)?;
        c.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;").map_err(db)?;
        Some(c)
    } else {
        None
    };
    let mut sql = if has(Format::Postgres) { Some(open(dir.join("data.sql"))?) } else { None };
    if let Some(w) = &mut sql {
        writeln!(w, "SET client_encoding = 'UTF8';").map_err(io)?;
    }
    let mut faults = open(dir.join("faults.jsonl"))?;
    let mut tables = Map::new();
    let mut fault_count = 0u64;

    for t in order(e) {
        let table = &e.spec.tables[t];
        let mut json = if has(Format::Jsonl) { Some(open(dir.join(format!("{}.jsonl", table.name)))?) } else { None };
        let cols = table.fields.iter().filter(|f| !f.hidden).map(|f| format!("\"{}\"", f.name)).collect::<Vec<_>>().join(", ");
        if let Some(w) = &mut sql {
            if !data_only {
                writeln!(w, "{}", create_table(e, t, true)).map_err(io)?;
            }
            writeln!(w, "COPY \"{}\" ({cols}) FROM stdin;", table.name).map_err(io)?;
        }
        if let Some(c) = &conn {
            c.execute_batch(&create_table(e, t, false)).map_err(db)?;
        }
        let mut count = 0;
        let slots = e.slots[t];
        let batch = rayon::current_num_threads() as u64 * 2;
        for first in (0..slots.div_ceil(CHUNK)).step_by(batch as usize) {
            let chunks: Vec<Chunk> = (first..(first + batch).min(slots.div_ceil(CHUNK)))
                .into_par_iter()
                .map(|i| chunk(e, t, i * CHUNK..((i + 1) * CHUNK).min(slots), formats))
                .collect();
            let tx = conn.as_mut().map(|c| c.transaction()).transpose().map_err(db)?;
            for c in &chunks {
                count += c.count;
                if let Some(w) = &mut json {
                    w.write_all(c.json.as_bytes()).map_err(io)?;
                }
                if let Some(w) = &mut sql {
                    w.write_all(c.copy.as_bytes()).map_err(io)?;
                }
                if let Some(tx) = &tx {
                    let marks = vec!["?"; table.fields.iter().filter(|f| !f.hidden).count()].join(",");
                    let mut stmt = tx.prepare_cached(&format!("INSERT INTO \"{}\" VALUES ({marks})", table.name)).map_err(db)?;
                    for r in &c.rows {
                        stmt.execute(params_from_iter(r)).map_err(db)?;
                    }
                }
                fault_count += c.faults.lines().count() as u64;
                faults.write_all(c.faults.as_bytes()).map_err(io)?;
            }
            if let Some(tx) = tx {
                tx.commit().map_err(db)?;
            }
        }
        if let Some(mut w) = json {
            w.flush().map_err(io)?;
        }
        if let Some(w) = &mut sql {
            writeln!(w, "\\.").map_err(io)?;
        }
        tables.insert(table.name.clone(), count.into());
    }
    if let Some(mut w) = sql {
        w.flush().map_err(io)?;
    }
    faults.flush().map_err(io)?;
    drop(conn);

    let mut bytes = Map::new();
    for entry in fs::read_dir(dir).map_err(io)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != RECEIPT {
            bytes.insert(name, entry.metadata().map_err(io)?.len().into());
        }
    }
    let receipt = json!({
        "status": "done",
        "engine": env!("CARGO_PKG_VERSION"),
        "seed": e.spec.seed,
        "rows": tables,
        "faults_injected": fault_count,
        "files": bytes,
        "seconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
    });
    fs::write(dir.join(RECEIPT), serde_json::to_string_pretty(&receipt).unwrap()).map_err(io)?;
    Ok(receipt)
}

/// Appends the generated JSONL into tables that already exist in a SQLite database.
pub fn load_sqlite(e: &Engine, dir: &Path, database: &Path) -> Result<Value, String> {
    let db = |e: rusqlite::Error| e.to_string();
    if !database.is_absolute() || !database.is_file() {
        return Err("sqlite_path must be an existing database file (absolute path)".into());
    }
    let mut conn = Connection::open(database).map_err(db)?;
    let tx = conn.transaction().map_err(db)?;
    let mut done = Map::new();
    for t in order(e) {
        let table = &e.spec.tables[t];
        let existing: Vec<String> = {
            let mut s = tx.prepare("SELECT name FROM pragma_table_info(?1)").map_err(db)?;
            let rows = s.query_map([&table.name], |r| r.get(0)).map_err(db)?;
            rows.collect::<Result<_, _>>().map_err(db)?
        };
        let cols: Vec<&str> = table.fields.iter().map(|f| f.name.as_str()).filter(|n| existing.iter().any(|c| c.eq_ignore_ascii_case(n))).collect();
        if cols.is_empty() {
            return Err(format!("database has no table '{}' with matching columns", table.name));
        }
        let names = cols.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(",");
        let marks = vec!["?"; cols.len()].join(",");
        let mut stmt = tx.prepare(&format!("INSERT INTO \"{}\" ({names}) VALUES ({marks})", table.name)).map_err(db)?;
        let text = fs::read_to_string(dir.join(format!("{}.jsonl", table.name))).map_err(|_| format!("generate jsonl first: {}.jsonl missing", table.name))?;
        let mut n = 0u64;
        for line in text.lines() {
            let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
            stmt.execute(params_from_iter(cols.iter().map(|c| sql_value(crate::check::get(&row, c))))).map_err(db)?;
            n += 1;
        }
        done.insert(table.name.clone(), n.into());
    }
    tx.commit().map_err(db)?;
    Ok(json!({"loaded": done}))
}
