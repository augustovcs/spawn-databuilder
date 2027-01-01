//! Checks generated files against the spec's rules. Reads the output instead of asking the
//! engine, so a generator bug shows up here.

use crate::engine::{as_time, calc, map_value};
use crate::spec::{Kind, RangeBy, Spec};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

static NULL: Value = Value::Null;

fn widest(min: f64, max: f64, by: &Option<RangeBy>) -> (f64, f64) {
    by.iter().flat_map(|b| b.cases.values()).fold((min, max), |(lo, hi), c| (lo.min(c[0]), hi.max(c[1])))
}

/// Reads field "a.b" from a nested row.
pub fn get<'a>(row: &'a Value, name: &str) -> &'a Value {
    name.split('.').fold(row, |v, p| v.get(p).unwrap_or(&NULL))
}

fn lines(path: &Path) -> Result<impl Iterator<Item = Result<Value, String>>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(BufReader::new(file).lines().map(|l| serde_json::from_str(&l.map_err(|e| e.to_string())?).map_err(|e| e.to_string())))
}

#[derive(Default)]
struct Report {
    violations: HashMap<String, u64>,
    explained: u64,
    examples: Vec<Value>,
    injected: HashSet<(String, String, String)>,
    duplicates: HashSet<(String, String)>,
}

impl Report {
    fn add(&mut self, rule: &str, table: &str, field: &str, id: &Value, detail: String) {
        if self.injected.contains(&(table.into(), id.to_string(), field.into())) {
            self.explained += 1;
            return;
        }
        let seen = self.violations.entry(format!("{rule}:{table}.{field}")).or_default();
        *seen += 1;
        if *seen <= 3 {
            self.examples.push(json!({"rule": rule, "table": table, "field": field, "id": id, "detail": detail}));
        }
    }
}

pub fn validate(spec: &Spec, dir: &Path) -> Result<Value, String> {
    let mut rep = Report::default();
    if dir.join("faults.jsonl").is_file() {
        for f in lines(&dir.join("faults.jsonl"))? {
            let f = f?;
            let (t, id) = (f["table"].as_str().unwrap_or("").to_string(), f["id"].to_string());
            match f["field"].as_str() {
                Some(field) => {
                    rep.injected.insert((t, id, field.into()));
                }
                None => {
                    rep.duplicates.insert((t, id));
                }
            }
        }
    }

    // Which parent values each rule needs: table -> paths relative to that table.
    let mut needed: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut want = |t: usize, path: &str| {
        for &(t, f) in spec.resolve(t, path).unwrap_or_default().iter().skip(1) {
            needed.entry(t).or_default().insert(f);
        }
    };
    for (t, table) in spec.tables.iter().enumerate() {
        for f in &table.fields {
            match &f.kind {
                Kind::After { from, .. } | Kind::Sequence { from, .. } | Kind::Copy { from } | Kind::Map { from, .. } => want(t, from),
                Kind::Share { of, .. } => want(t, of),
                Kind::Calc { args, .. } => args.iter().filter_map(Value::as_str).for_each(|p| want(t, p)),
                _ => {}
            }
        }
        if let Some(per) = &table.per {
            if let Some(c) = &per.when {
                want(t, &format!("{}.{}", per.ref_field, c.field));
            }
        }
        if let Some(k) = &table.keep_if {
            want(t, &k.left);
            want(t, &k.right);
        }
    }

    // Pass 1: keys (and the values other tables will look up).
    let mut keys: Vec<HashMap<String, Box<[Value]>>> = vec![HashMap::new(); spec.tables.len()];
    // Per parent row only the looked-up values, in `columns[t]` order: a map per row costs gigabytes.
    let columns: Vec<Vec<usize>> = (0..spec.tables.len()).map(|t| needed.get(&t).into_iter().flatten().copied().collect()).collect();
    let mut counts = Map::new();
    for (t, table) in spec.tables.iter().enumerate() {
        let pk = &table.fields[table.pk().expect("checked")].name;
        // a hidden key is not in the files, so there is nothing to check it against
        let hidden_key = table.fields[table.pk().expect("checked")].hidden;
        let mut n = 0u64;
        for row in lines(&dir.join(format!("{}.jsonl", table.name)))? {
            let row = row?;
            n += 1;
            let id = get(&row, pk);
            let keep: Box<[Value]> = columns[t].iter().map(|&f| get(&row, &table.fields[f].name).clone()).collect();
            if hidden_key {
                continue;
            }
            if id.is_null() {
                rep.add("null_key", &table.name, pk, id, "primary key is null".into());
            } else if keys[t].insert(id.to_string(), keep).is_some() && !rep.duplicates.contains(&(table.name.clone(), id.to_string())) {
                rep.add("duplicate_key", &table.name, pk, id, "primary key repeats".into());
            }
        }
        if !hidden_key && matches!(table.fields[table.pk().expect("checked")].kind, Kind::Serial) {
            let max = keys[t].keys().filter_map(|k| k.parse::<usize>().ok()).max().unwrap_or(0);
            if max != keys[t].len() {
                rep.add("serial_gaps", &table.name, pk, &Value::from(max), format!("{} rows but highest id is {max}", keys[t].len()));
            }
        }
        counts.insert(table.name.clone(), n.into());
    }

    // Pass 2: every rule, row by row.
    let lookup = |t: usize, row: &Value, path: &str, injected: &HashSet<(String, String, String)>| -> Value {
        let Some(hops) = spec.resolve(t, path) else { return Value::Null };
        let mut current: Option<(usize, &[Value])> = None;
        let mut id = get(row, &spec.tables[t].fields[spec.tables[t].pk().expect("checked")].name).to_string();
        for (i, &(ht, hf)) in hops.iter().enumerate() {
            let name = &spec.tables[ht].fields[hf].name;
            let v = match current {
                None => get(row, name),
                Some((pt, m)) => columns[pt].iter().position(|&c| c == hf).map_or(&NULL, |i| &m[i]),
            };
            // unverifiable: the emitted parent value is not the one the child was built from
            if injected.contains(&(spec.tables[ht].name.clone(), id.clone(), name.clone())) {
                return Value::Null;
            }
            if i == hops.len() - 1 {
                return v.clone();
            }
            id = v.to_string();
            match keys[hops[i + 1].0].get(&v.to_string()) {
                Some(m) => current = Some((hops[i + 1].0, m)),
                None => return Value::Null,
            }
        }
        Value::Null
    };

    for (t, table) in spec.tables.iter().enumerate() {
        let name = &table.name;
        let pk = &table.fields[table.pk().expect("checked")].name;
        let schema = match &table.schema {
            Some(s) => Some(jsonschema::validator_for(s).map_err(|e| format!("{name}.schema: {e}"))?),
            None => None,
        };
        let mut shares: HashMap<(String, String), (f64, f64)> = HashMap::new();
        let mut seen: HashSet<String> = HashSet::new();
        for row in lines(&dir.join(format!("{name}.jsonl")))? {
            let row = row?;
            let id = get(&row, pk).clone();
            // only rows with an injected duplicate can repeat legitimately
            let dup = (name.clone(), id.to_string());
            let first_time = !rep.duplicates.contains(&dup) || seen.insert(dup.1);
            if let Some(schema) = &schema {
                for err in schema.iter_errors(&row) {
                    let field = err.instance_path().to_string().trim_start_matches('/').replace('/', ".");
                    rep.add("schema", name, &field, &id, err.to_string());
                }
            }
            if let Some(per) = &table.per {
                if let Some(c) = &per.when {
                    let parent = lookup(t, &row, &format!("{}.{}", per.ref_field, c.field), &rep.injected);
                    if !parent.is_null() && !c.values.contains(&parent) {
                        rep.add("child_of_wrong_parent", name, &per.ref_field, &id, format!("parent {} = {parent}", c.field));
                    }
                }
            }
            if let Some(k) = &table.keep_if {
                let (l, r) = (lookup(t, &row, &k.left, &rep.injected), lookup(t, &row, &k.right, &rep.injected));
                let num = |v: &Value| v.as_f64().or_else(|| as_time(v).map(|x| x as f64));
                if let (Some(a), Some(b)) = (num(&l), num(&r)) {
                    let ok = match k.op.as_str() { "lt" => a < b, "le" => a <= b, "gt" => a > b, _ => a >= b };
                    if !ok {
                        rep.add("keep_if", name, &k.left, &id, format!("{l} not {} {r}", k.op));
                    }
                }
            }
            for f in table.fields.iter().filter(|f| !f.hidden) {
                let v = get(&row, &f.name);
                let fname = &f.name;
                if let Some(c) = &f.only_when {
                    let other = get(&row, &c.field);
                    if !c.values.contains(other) {
                        if !v.is_null() && !rep.injected.contains(&(name.clone(), id.to_string(), c.field.clone())) {
                            rep.add("should_be_null", name, fname, &id, format!("{} = {other}", c.field));
                        }
                        continue;
                    }
                }
                let modeled_null = f.null_rate.is_some_and(|p| p > 0.0);
                if v.is_null() {
                    // values derived from a parent may be null because the parent value is
                    let derived = matches!(f.kind, Kind::Copy { .. } | Kind::Calc { .. } | Kind::Switch { .. } | Kind::Lookup { .. } | Kind::Ref { earlier: true, .. } | Kind::Ref { above: Some(_), .. } | Kind::After { .. } | Kind::Sequence { .. } | Kind::Share { .. } | Kind::Const { .. } | Kind::Choice { .. } | Kind::Map { .. });
                    if !modeled_null && !derived {
                        rep.add("null", name, fname, &id, "unexpected null".into());
                    }
                    continue;
                }
                let bad: Option<String> = match &f.kind {
                    // with `by`, any of the declared ranges is accepted
                    Kind::Int { min, max, by, .. } => {
                        let (lo, hi) = widest(*min as f64, *max as f64, by);
                        (!v.as_i64().is_some_and(|x| x as f64 >= lo && x as f64 <= hi)).then(|| format!("{v} outside {lo}..{hi}"))
                    }
                    Kind::Float { min, max, by, .. } => {
                        let (lo, hi) = widest(*min, *max, by);
                        (!v.as_f64().is_some_and(|x| x >= lo - 0.01 && x <= hi + 0.01)).then(|| format!("{v} outside {lo}..{hi}"))
                    }
                    Kind::Bool { .. } => (!v.is_boolean()).then(|| format!("{v} is not boolean")),
                    Kind::Choice { values, .. } => (!values.contains(v)).then(|| format!("{v} not in values")),
                    Kind::Const { value } => (v != value).then(|| format!("{v} != {value}")),
                    Kind::Email => (!v.as_str().is_some_and(|s| s.ends_with("@example.com"))).then(|| format!("{v} is not a reserved-domain email")),
                    Kind::Ref { table: p, .. } => {
                        let p = spec.table(p).expect("checked");
                        (!keys[p].contains_key(&v.to_string())).then(|| format!("{v} not found in {}", spec.tables[p].name))
                    }
                    Kind::Timestamp { start, end, .. } => {
                        let (a, b) = (crate::spec::parse_time(start).unwrap(), crate::spec::parse_time(end).unwrap());
                        (!as_time(v).is_some_and(|x| x >= a && x <= b)).then(|| format!("{v} outside {start}..{end}"))
                    }
                    Kind::After { from, min_secs, max_secs } => {
                        as_time(&lookup(t, &row, from, &rep.injected)).zip(as_time(v)).filter(|(a, x)| x - a < *min_secs || x - a > *max_secs).map(|(a, x)| format!("{x} - {a} outside delay range"))
                    }
                    Kind::Sequence { from, step_secs } => {
                        as_time(&lookup(t, &row, from, &rep.injected)).zip(as_time(v)).filter(|(a, x)| *step_secs != 0 && ((x - a) % step_secs != 0 || (x - a) / step_secs < 0)).map(|(a, x)| format!("{x} is not a step after {a}"))
                    }
                    Kind::Copy { from } => {
                        let want = lookup(t, &row, from, &rep.injected);
                        (!want.is_null() && *v != want).then(|| format!("{v} != parent {want}"))
                    }
                    Kind::Map { from, values, default } => {
                        let want = map_value(&lookup(t, &row, from, &rep.injected), values, default);
                        let from_value = lookup(t, &row, from, &rep.injected);
                        (!from_value.is_null() && *v != want).then(|| format!("{v} != mapped {want}"))
                    }
                    Kind::Calc { op, args } => {
                        let vals: Vec<Value> = args.iter().map(|a| match a {
                            Value::String(p) => lookup(t, &row, p, &rep.injected),
                            v => v.clone(),
                        }).collect();
                        let want = calc(op, &vals);
                        (!want.is_null() && (want.as_f64().unwrap_or(0.0) - v.as_f64().unwrap_or(f64::MAX)).abs() > 1e-6).then(|| format!("{v} != {op} = {want}"))
                    }
                    Kind::Share { of, .. } => {
                        if let (Some(total), Some(x)) = (lookup(t, &row, of, &rep.injected).as_f64(), v.as_f64()) {
                            // siblings are summed only when they split their parent's value; otherwise each row is bounded alone
                            let split = table.per.as_ref().filter(|p| of.strip_prefix(p.ref_field.as_str()).is_some_and(|rest| rest.starts_with('.')));
                            let parent = split.map_or_else(|| id.to_string(), |p| get(&row, &p.ref_field).to_string());
                            if first_time {
                                let e = shares.entry((fname.clone(), parent)).or_insert((0.0, total));
                                e.0 += x;
                            }
                        }
                        v.as_f64().is_some_and(|x| x < 0.0).then(|| format!("{v} is negative"))
                    }
                    _ => None,
                };
                if let Some(detail) = bad {
                    rep.add("rule", name, fname, &id, detail);
                }
            }
        }
        for ((field, parent), (sum, total)) in shares {
            if sum > total + 1e-6 {
                rep.add("sum_exceeds_parent", name, &field, &Value::String(parent), format!("sum {sum} > {total}"));
            }
        }
    }

    let total: u64 = rep.violations.values().sum();
    let mut violations: Vec<_> = rep.violations.into_iter().collect();
    violations.sort();
    // rules this validator does not recompute: check them in the database or by hand
    let unchecked: Vec<String> = spec.tables.iter().flat_map(|t| t.fields.iter().filter(|f| matches!(f.kind, Kind::Template { .. } | Kind::Switch { .. } | Kind::Sum { .. } | Kind::Count { .. } | Kind::Lookup { .. } | Kind::TreePath { .. } | Kind::Rollup { .. })).map(move |f| format!("{}.{}", t.name, f.name))).collect();
    Ok(json!({
        "unchecked": unchecked,
        "ok": total == 0,
        "rows": counts,
        "violations": total,
        "by_rule": violations.into_iter().collect::<HashMap<_, _>>(),
        "explained_by_injected_faults": rep.explained,
        "examples": rep.examples,
    }))
}
