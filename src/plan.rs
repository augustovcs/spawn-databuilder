//! Size planning, the confirmation token and the data profile shown in the web panel.

use crate::check::get;
use crate::engine::{as_time, iso, Engine, Rng};
use crate::out;
use crate::spec::{Kind, Spec};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

/// At most one of these may be set. None means the spec's own row counts.
#[derive(Default)]
pub struct Size {
    pub scale: Option<f64>,
    pub target_mb: Option<f64>,
    pub target_gb: Option<f64>,
    pub target_rows: Option<u64>,
}

pub struct TableEstimate {
    pub name: String,
    pub rows: u64,
    pub bytes: f64,
}

/// Expected rows and JSONL bytes per table, from an evenly spread sample. Exact for small tables.
pub fn estimate(e: &Engine) -> Vec<TableEstimate> {
    (0..e.spec.tables.len())
        .map(|t| {
            let slots = e.slots[t];
            let n = slots.min(400);
            let step = slots / n.max(1);
            let (mut rows, mut bytes) = (0u64, 0usize);
            for i in 0..n {
                // random offset inside each stride, or `per` tables would only sample first children
                let offset = if step > 1 { Rng::new(&[t as u64, i]).below(step) } else { 0 };
                let slot = i * step + offset;
                let (text, count) = out::json_rows(e, t, slot..slot + 1);
                rows += count;
                bytes += text.len();
            }
            let factor = slots as f64 / n.max(1) as f64;
            TableEstimate { name: e.spec.tables[t].name.clone(), rows: (rows as f64 * factor).round() as u64, bytes: bytes as f64 * factor }
        })
        .collect()
}

pub fn sized(spec: Spec, size: &Size) -> Result<Engine, String> {
    let asked = [size.scale, size.target_mb, size.target_gb, size.target_rows.map(|n| n as f64)];
    if asked.iter().flatten().count() > 1 {
        return Err("set only one of scale, target_mb, target_gb, target_rows".into());
    }
    if asked.iter().flatten().any(|v| !(*v > 0.0 && v.is_finite())) {
        return Err("the size must be > 0".into());
    }
    let mb = size.target_mb.or(size.target_gb.map(|g| g * 1024.0));
    let scale = if size.target_rows.is_none() && mb.is_none() {
        size.scale.unwrap_or(1.0)
    } else {
        let base = estimate(&Engine::new(spec.clone(), 1.0)?);
        match size.target_rows {
            Some(n) => n as f64 / base.iter().map(|t| t.rows).sum::<u64>().max(1) as f64,
            None => mb.unwrap_or(1.0) * 1024.0 * 1024.0 / base.iter().map(|t| t.bytes).sum::<f64>().max(1.0),
        }
    };
    Engine::new(spec, scale)
}

/// Bound to the schema (table and field names) and the size, not to the rules: a rule fix after
/// validation does not need a new confirmation, a different schema or volume does.
pub fn confirm_token(e: &Engine) -> String {
    let mut h = DefaultHasher::new();
    for (t, slots) in e.spec.tables.iter().zip(&e.slots) {
        t.name.hash(&mut h);
        t.fields.iter().for_each(|f| f.name.hash(&mut h));
        slots.hash(&mut h);
    }
    format!("{:08x}", h.finish() as u32)
}

pub fn plan(e: &Engine) -> Value {
    let tables = estimate(e);
    let mb = |b: f64| (b / 1048576.0 * 100.0).round() / 100.0;
    json!({
        "tables": tables.iter().map(|t| json!({"name": t.name, "rows": t.rows, "jsonl_mb": mb(t.bytes)})).collect::<Vec<_>>(),
        "total_rows": tables.iter().map(|t| t.rows).sum::<u64>(),
        "jsonl_mb": mb(tables.iter().map(|t| t.bytes).sum()),
        "confirm": confirm_token(e),
        "next": "Show tables, rows and size to the user and wait for an explicit yes. Only then send /generate with this confirm value.",
    })
}

const SAMPLE_SLOTS: u64 = 2000;
const PREVIEW_ROWS: usize = 50;

fn parse(text: &str) -> Vec<Value> {
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Statistics, preview rows and parent/child examples, computed from samples of the engine's rows.
pub fn profile(e: &Engine) -> Value {
    let tables: Vec<Value> = (0..e.spec.tables.len())
        .map(|t| {
            let table = &e.spec.tables[t];
            let slots = e.slots[t];
            let step = (slots / SAMPLE_SLOTS).max(1);
            let sample: Vec<Value> = (0..slots.min(SAMPLE_SLOTS))
                .flat_map(|i| parse(&out::json_rows(e, t, i * step..i * step + 1).0))
                .collect();
            let first = parse(&out::json_rows(e, t, 0..slots.min(400)).0);
            let columns: Vec<Value> = table.fields.iter().map(|f| column(&f.name, &f.kind, &sample)).collect();
            let pk = table.pk().map(|i| table.fields[i].name.clone()).unwrap_or_default();
            let refs: Vec<Value> = table
                .fields
                .iter()
                .filter_map(|f| {
                    let Kind::Ref { table: parent, .. } = &f.kind else { return None };
                    let per = table.per.as_ref().filter(|p| p.ref_field == f.name);
                    Some(json!({
                        "field": f.name, "table": parent,
                        "label": per.map_or_else(|| "N:1".to_string(), |p| format!("{}..{} per parent, {:.0}% of parents", p.min, p.max, p.p * 100.0)),
                        "examples": families(&first, &f.name, &pk),
                    }))
                })
                .collect();
            json!({
                "name": table.name, "sampled": sample.len(), "columns": columns, "refs": refs,
                "preview": first.iter().take(PREVIEW_ROWS).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!(tables)
}

/// Up to three parents with the most children among the first rows.
fn families(rows: &[Value], field: &str, pk: &str) -> Vec<Value> {
    let mut groups: Vec<(Value, Vec<Value>)> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let parent = get(row, field);
        if parent.is_null() {
            continue;
        }
        let i = *at.entry(parent.to_string()).or_insert_with(|| {
            groups.push((parent.clone(), vec![]));
            groups.len() - 1
        });
        groups[i].1.push(get(row, pk).clone());
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    groups.iter().take(3).map(|(p, c)| json!({"parent": p, "total": c.len(), "children": c.iter().take(6).collect::<Vec<_>>()})).collect()
}

fn column(name: &str, kind: &Kind, sample: &[Value]) -> Value {
    let type_name = serde_json::to_value(kind).ok().and_then(|v| v["type"].as_str().map(String::from)).unwrap_or_default();
    let values: Vec<&Value> = sample.iter().map(|r| get(r, name)).filter(|v| !v.is_null()).collect();
    let nulls = if sample.is_empty() { 0.0 } else { 100.0 * (sample.len() - values.len()) as f64 / sample.len() as f64 };
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for v in &values {
        *counts.entry(v.as_str().map_or_else(|| v.to_string(), String::from)).or_default() += 1;
    }
    let distinct = counts.len();
    // keys and constants have no distribution worth drawing
    let key = matches!(kind, Kind::Id { .. } | Kind::Serial | Kind::Ref { .. } | Kind::Const { .. });
    let times: Option<Vec<i64>> = matches!(kind, Kind::Timestamp { .. } | Kind::After { .. } | Kind::Sequence { .. })
        .then(|| values.iter().filter_map(|v| as_time(v)).collect());
    let chart = if key || values.is_empty() {
        Value::Null
    } else if let Some(times) = times.filter(|t| !t.is_empty()) {
        let (lo, hi) = (*times.iter().min().unwrap(), *times.iter().max().unwrap());
        let day = |t: i64| iso(t).as_str().map_or_else(String::new, |s| s[..10].to_string());
        histogram(&times.iter().map(|t| *t as f64).collect::<Vec<_>>(), lo as f64, hi as f64, |x| day(x as i64))
    } else if distinct <= 12 && distinct < values.len() {
        let mut top: Vec<(&String, &u64)> = counts.iter().collect();
        if !values.iter().all(|v| v.is_number()) {
            top.sort_by_key(|c| std::cmp::Reverse(*c.1));
        } else {
            top.sort_by(|a, b| a.0.parse::<f64>().unwrap_or(0.0).total_cmp(&b.0.parse().unwrap_or(0.0)));
        }
        json!({"kind": "bars", "labels": top.iter().map(|c| c.0).collect::<Vec<_>>(), "counts": top.iter().map(|c| c.1).collect::<Vec<_>>()})
    } else if values.iter().all(|v| v.is_number()) {
        let nums: Vec<f64> = values.iter().filter_map(|v| v.as_f64()).collect();
        let lo = nums.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        histogram(&nums, lo, hi, |x| if x.abs() >= 100.0 { format!("{x:.0}") } else { format!("{x:.1}") })
    } else {
        Value::Null
    };
    json!({"name": name, "type": type_name, "nulls": (nulls * 10.0).round() / 10.0, "distinct": distinct, "chart": chart})
}

fn histogram(values: &[f64], lo: f64, hi: f64, label: impl Fn(f64) -> String) -> Value {
    const BINS: usize = 12;
    let width = ((hi - lo) / BINS as f64).max(f64::MIN_POSITIVE);
    let mut counts = [0u64; BINS];
    for v in values {
        counts[(((v - lo) / width) as usize).min(BINS - 1)] += 1;
    }
    let labels: Vec<String> = (0..BINS).map(|i| label(lo + width * i as f64)).collect();
    json!({"kind": "columns", "labels": labels, "counts": counts, "min": label(lo), "max": label(hi)})
}
