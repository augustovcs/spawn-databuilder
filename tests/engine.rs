use spawn_databuilder::engine::Engine;
use spawn_databuilder::out::{generate, Format};
use spawn_databuilder::spec::Spec;
use spawn_databuilder::check::validate;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const ALL: [Format; 3] = [Format::Jsonl, Format::Sqlite, Format::Postgres];

fn example(name: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(format!("{}/examples/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("spawn-databuilder-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    d
}

fn run(v: Value, name: &str) -> (Spec, PathBuf, Value) {
    let spec = Spec::from_value(v).unwrap();
    let d = dir(name);
    let m = generate(&Engine::new(spec.clone(), 1.0).unwrap(), &d, &ALL, false).unwrap();
    (spec, d, m)
}

#[test]
fn examples_generate_and_pass_validation() {
    for name in ["stripe-billing", "marketplace-br"] {
        let (spec, d, m) = run(example(name), name);
        let report = validate(&spec, &d).unwrap();
        assert_eq!(report["ok"], true, "{name}: {report}");
        for (table, n) in m["rows"].as_object().unwrap() {
            assert!(n.as_u64().unwrap() > 0, "{name}.{table} is empty");
        }
        fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn same_seed_same_bytes_with_any_thread_count() {
    let spec = Spec::from_value(example("stripe-billing")).unwrap();
    let mut outputs = vec![];
    for threads in [1, 7] {
        let d = dir(&format!("threads{threads}"));
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| generate(&Engine::new(spec.clone(), 3.0).unwrap(), &d, &ALL, false).unwrap());
        outputs.push((fs::read(d.join("data.sql")).unwrap(), fs::read(d.join("charges.jsonl")).unwrap()));
        fs::remove_dir_all(d).unwrap();
    }
    assert!(outputs[0] == outputs[1]);
    let mut other = spec;
    other.seed += 1;
    let d = dir("seed");
    generate(&Engine::new(other, 3.0).unwrap(), &d, &ALL, false).unwrap();
    assert!(fs::read(d.join("charges.jsonl")).unwrap() != outputs[0].1);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn business_rules_hold_in_the_data() {
    let (_, d, _) = run(example("stripe-billing"), "rules");
    let read = |t: &str| -> Vec<Value> { fs::read_to_string(d.join(format!("{t}.jsonl"))).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect() };
    let by_id = |t: &str| -> HashMap<String, Value> { read(t).into_iter().map(|r| (r["id"].as_str().unwrap().to_string(), r)).collect() };
    let charges = by_id("charges");
    let mut refunded: HashMap<String, i64> = HashMap::new();
    for r in read("refunds") {
        let id = r["charge"].as_str().unwrap();
        assert_eq!(charges[id]["status"], "succeeded");
        *refunded.entry(id.into()).or_default() += r["amount"].as_i64().unwrap();
    }
    for (id, sum) in refunded {
        assert!(sum <= charges[&id]["amount"].as_i64().unwrap(), "{id} over-refunded");
    }
    let subs = by_id("subscriptions");
    for i in read("invoices") {
        let s = &subs[i["subscription"].as_str().unwrap()];
        if let Some(canceled) = s["canceled_at"].as_i64() {
            assert!(i["created"].as_i64().unwrap() <= canceled, "invoice after cancel");
        }
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn validator_catches_tampering() {
    let (spec, d, _) = run(example("stripe-billing"), "tamper");
    let edit = |file: &str, f: &dyn Fn(&mut Value)| {
        let path = d.join(file);
        let text = fs::read_to_string(&path).unwrap();
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        let mut row: Value = serde_json::from_str(&lines[0]).unwrap();
        f(&mut row);
        lines[0] = row.to_string();
        fs::write(path, lines.join("\n")).unwrap();
    };
    edit("subscriptions.jsonl", &|r| r["customer"] = json!("cus_nope"));
    edit("charges.jsonl", &|r| r["amount"] = json!(1));
    edit("refunds.jsonl", &|r| r["amount"] = json!(99_999_999));
    edit("customers.jsonl", &|r| r["livemode"] = json!("yes"));
    let report = validate(&spec, &d).unwrap();
    let rules = report["by_rule"].to_string();
    for expected in ["rule:subscriptions.customer", "rule:charges.amount", "sum_exceeds_parent:refunds.amount", "rule:customers.livemode", "schema:customers.livemode"] {
        assert!(rules.contains(expected), "missed {expected}: {rules}");
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn injected_faults_are_all_accounted_for() {
    let mut v = example("stripe-billing");
    v["faults"] = json!({"null_rate": 0.02, "duplicate_rate": 0.01, "disorder_rate": 0.05});
    let (spec, d, m) = run(v, "faults");
    assert!(m["faults_injected"].as_u64().unwrap() > 100);
    let report = validate(&spec, &d).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    assert!(report["explained_by_injected_faults"].as_u64().unwrap() > 0);
    // without the fault log the same data must look broken
    fs::write(d.join("faults.jsonl"), "").unwrap();
    assert_eq!(validate(&spec, &d).unwrap()["ok"], false);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn bad_specs_are_rejected() {
    let table = |fields: Value| json!({"version": 1, "seed": 1, "tables": [{"name": "t", "rows": 1, "fields": fields}]});
    let err = |v: Value| Spec::from_value(v).err().expect("should fail").join("; ");
    let id = json!({"name": "id", "type": "id"});
    assert!(err(table(json!([id, {"name": "x", "type": "teleport"}]))).contains("teleport"));
    assert!(err(table(json!([id, {"name": "x", "type": "bool", "nul_rate": 0.1}]))).contains("nul_rate"));
    assert!(err(table(json!([id, {"name": "a", "type": "copy", "from": "b"}, {"name": "b", "type": "copy", "from": "a"}]))).contains("cycle"));
    assert!(err(table(json!([id, {"name": "x\"; drop", "type": "bool"}]))).contains("name"));
    assert!(err(table(json!([{"name": "x", "type": "bool"}]))).contains("id or serial"));
}

#[test]
fn never_writes_over_a_foreign_folder() {
    let spec = Spec::from_value(example("marketplace-br")).unwrap();
    let d = dir("foreign");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("important.txt"), "keep").unwrap();
    assert!(generate(&Engine::new(spec, 1.0).unwrap(), &d, &ALL, false).is_err());
    assert_eq!(fs::read_to_string(d.join("important.txt")).unwrap(), "keep");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn serial_keys_have_no_gaps_in_child_tables() {
    let (spec, d, _) = run(example("marketplace-br"), "serial");
    let ids: Vec<u64> = fs::read_to_string(d.join("messages.jsonl")).unwrap().lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["id"].as_u64().unwrap()).collect();
    assert_eq!(ids, (1..=ids.len() as u64).collect::<Vec<_>>());
    assert_eq!(validate(&spec, &d).unwrap()["ok"], true);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn size_and_confirmation_token() {
    use spawn_databuilder::plan::{confirm_token, estimate, sized, Size};
    let spec = || Spec::from_value(example("stripe-billing")).unwrap();
    let rows = |n| sized(spec(), &Size { target_rows: Some(n), ..Default::default() }).unwrap();
    let e = rows(20_000);
    let total: u64 = estimate(&e).iter().map(|t| t.rows).sum();
    assert!((16_000..24_000).contains(&total), "asked 20000, planned {total}");
    assert_eq!(confirm_token(&e), confirm_token(&rows(20_000)));
    assert_ne!(confirm_token(&e), confirm_token(&rows(40_000)), "a new size needs a new yes");
    assert!(sized(spec(), &Size { target_rows: Some(10), target_gb: Some(1.0), ..Default::default() }).is_err());
    assert!(sized(spec(), &Size { target_mb: Some(-1.0), ..Default::default() }).is_err());
}

#[test]
fn share_of_the_rows_own_value_is_not_split_between_siblings() {
    let spec = Spec::from_value(json!({"version": 1, "seed": 3, "tables": [
        {"name": "carts", "rows": 50, "fields": [{"name": "id", "type": "serial"}]},
        {"name": "items", "per": {"ref": "cart_id", "min": 3, "max": 5}, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "cart_id", "type": "ref", "table": "carts"},
            {"name": "total", "type": "int", "min": 1000, "max": 9000},
            {"name": "discounted", "type": "share", "of": "total", "min": 0.75, "max": 1.0}
        ]}
    ]}))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("spawn-share-{}", std::process::id()));
    let e = Engine::new(spec.clone(), 1.0).unwrap();
    generate(&e, &dir, &[Format::Jsonl], false).unwrap();
    for line in fs::read_to_string(dir.join("items.jsonl")).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let (total, part) = (row["total"].as_i64().unwrap(), row["discounted"].as_i64().unwrap());
        assert!(part <= total && part >= total * 3 / 4 - 1, "{part} of {total}");
    }
    assert_eq!(validate(&spec, &dir).unwrap()["violations"], 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn hidden_fields_give_composite_keys_without_extra_columns() {
    let spec = Spec::from_value(json!({"version": 1, "seed": 5, "tables": [
        {"name": "offers", "rows": 40, "fields": [
            {"name": "row_id", "type": "serial", "hidden": true},
            {"name": "offer", "type": "int", "min": 1, "max": 9},
            {"name": "product", "type": "int", "min": 100, "max": 999}
        ]},
        {"name": "lines", "rows": 200, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "picked", "type": "ref", "table": "offers", "hidden": true},
            {"name": "offer", "type": "copy", "from": "picked.offer"},
            {"name": "product", "type": "copy", "from": "picked.product"}
        ]}
    ]}))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("spawn-hidden-{}", std::process::id()));
    generate(&Engine::new(spec.clone(), 1.0).unwrap(), &dir, &[Format::Jsonl, Format::Postgres, Format::Sqlite], false).unwrap();
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    let pairs: std::collections::HashSet<(i64, i64)> = read("offers.jsonl").lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).map(|r| (r["offer"].as_i64().unwrap(), r["product"].as_i64().unwrap())).collect();
    for line in read("lines.jsonl").lines() {
        let r: Value = serde_json::from_str(line).unwrap();
        assert!(pairs.contains(&(r["offer"].as_i64().unwrap(), r["product"].as_i64().unwrap())));
        assert!(r.get("picked").is_none());
    }
    let sql = read("data.sql");
    assert!(!sql.contains("picked") && !sql.contains("row_id"), "hidden columns leaked into the script");
    assert_eq!(validate(&spec, &dir).unwrap()["violations"], 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rules_across_rows_and_tables_hold() {
    let spec = Spec::from_value(json!({"version": 1, "seed": 9, "tables": [
        {"name": "sellers", "rows": 30, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "boss", "type": "ref", "table": "sellers", "earlier": true},
            {"name": "path", "type": "tree_path", "parent": "boss"},
            {"name": "first", "type": "first_name"},
            {"name": "login", "type": "template", "format": "{first|slug}.{id:04}@example.com"},
            {"name": "sales", "type": "sum", "table": "orders", "by": "seller", "field": "total"},
            {"name": "orders", "type": "count", "table": "orders", "by": "seller"}
        ]},
        {"name": "rates", "rows": 60, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "currency", "type": "choice", "values": ["BRL", "EUR"]},
            {"name": "day", "type": "timestamp", "start": "2025-01-01", "end": "2025-12-31"}
        ]},
        {"name": "orders", "rows": 400, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "seller", "type": "ref", "table": "sellers"},
            {"name": "online", "type": "bool"},
            {"name": "currency", "type": "choice", "values": ["BRL", "EUR"]},
            {"name": "at", "type": "timestamp", "start": "2025-06-01", "end": "2025-12-31"},
            {"name": "rate", "type": "lookup", "table": "rates", "match": {"currency": "currency"}, "latest": {"by": "day", "until": "at"}, "take": "id"},
            {"name": "total", "type": "sum", "table": "lines", "by": "order_id", "field": "cents"}
        ]},
        {"name": "lines", "per": {"ref": "order_id", "min": 5, "max": 5, "dist": "lognormal", "by": {"field": "online", "cases": {"true": [1, 3], "false": [5, 40]}}}, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "order_id", "type": "ref", "table": "orders"},
            {"name": "cents", "type": "int", "min": 100, "max": 9000}
        ]},
        {"name": "history", "per": {"ref": "line"}, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "line", "type": "ref", "table": "lines"},
            {"name": "kind", "type": "const", "value": "S"},
            {"name": "order_id", "type": "switch", "on": "kind", "cases": {"S": "line.order_id"}}
        ]},
        {"name": "bom", "rows": 200, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "assembly", "type": "ref", "table": "sellers"},
            {"name": "component", "type": "ref", "table": "sellers", "above": "assembly"}
        ]}
    ]}))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("spawn-cross-{}", std::process::id()));
    let e = Engine::new(spec.clone(), 1.0).unwrap();
    generate(&e, &dir, &[Format::Jsonl, Format::Postgres, Format::Sqlite], false).unwrap();
    let read = |t: &str| -> Vec<Value> { fs::read_to_string(dir.join(format!("{t}.jsonl"))).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect() };
    let (sellers, orders, lines, rates) = (read("sellers"), read("orders"), read("lines"), read("rates"));
    let n = |v: &Value| v.as_i64().unwrap_or(-1);

    for o in &orders {
        let mine: Vec<_> = lines.iter().filter(|l| l["order_id"] == o["id"]).collect();
        let allowed = if o["online"] == true { 1..=3 } else { 5..=40 };
        assert!(allowed.contains(&mine.len()), "{} lines for online={}", mine.len(), o["online"]);
        assert_eq!(n(&o["total"]), mine.iter().map(|l| n(&l["cents"])).sum::<i64>());
        let rate = rates.iter().find(|r| r["id"] == o["rate"]).expect("rate");
        assert_eq!(rate["currency"], o["currency"]);
        let older = rates.iter().filter(|r| r["currency"] == o["currency"] && n(&r["day"]) <= o["at"].as_i64().unwrap()).map(|r| n(&r["day"])).max();
        assert_eq!(Some(n(&rate["day"])), older, "not the latest rate before the order");
    }
    for s in &sellers {
        let mine: Vec<_> = orders.iter().filter(|o| o["seller"] == s["id"]).collect();
        assert_eq!(n(&s["orders"]), mine.len() as i64);
        assert_eq!(n(&s["sales"]), mine.iter().map(|o| n(&o["total"])).sum::<i64>());
        assert!(s["boss"].is_null() || n(&s["boss"]) < n(&s["id"]));
        let path = s["path"].as_str().unwrap();
        assert!(path.ends_with(&format!("/{}/", n(&s["id"]))));
        assert_eq!(s["login"].as_str().unwrap().split('@').next().unwrap().rsplit('.').next().unwrap(), format!("{:04}", n(&s["id"])));
    }
    for (h, l) in read("history").iter().zip(&lines) {
        assert_eq!(h["order_id"], l["order_id"]);
    }
    for b in read("bom") {
        assert!(b["component"].is_null() || n(&b["component"]) > n(&b["assembly"]));
    }
    let _ = fs::remove_dir_all(dir);
}

/// Same rule kinds outside commerce: sensors, a folder tree and recipes.
#[test]
fn ranges_vocabularies_and_rollups_work_in_any_domain() {
    let spec = Spec::from_value(json!({"version": 1, "seed": 11,
        "banks": {"unit": ["?"], "unit:temperature": ["celsius"], "unit:humidity": ["percent"]},
        "tables": [
        {"name": "readings", "rows": 500, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "kind", "type": "choice", "values": ["temperature", "humidity"]},
            {"name": "value", "type": "float", "min": 0.0, "max": 1.0, "by": {"on": "kind", "cases": {"temperature": [-10.0, 45.0], "humidity": [60.0, 99.0]}}},
            {"name": "unit", "type": "text", "bank": "unit", "by": "kind"},
            {"name": "operator", "type": "last_name"}
        ]},
        {"name": "folders", "rows": 300, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "inside", "type": "ref", "table": "folders", "earlier": true},
            {"name": "own_bytes", "type": "int", "min": 1, "max": 100},
            {"name": "total_bytes", "type": "rollup", "field": "own_bytes", "parent": "inside"}
        ]},
        {"name": "items", "rows": 120, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "own_grams", "type": "int", "min": 1, "max": 50},
            {"name": "grams", "type": "rollup", "field": "own_grams", "edges": {"table": "parts", "from": "whole", "to": "part", "times": "qty"}}
        ]},
        {"name": "parts", "rows": 100, "fields": [
            {"name": "id", "type": "serial"},
            {"name": "whole", "type": "ref", "table": "items"},
            {"name": "part", "type": "ref", "table": "items", "above": "whole"},
            {"name": "qty", "type": "int", "min": 1, "max": 3}
        ]}
    ]}))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("spawn-any-{}", std::process::id()));
    generate(&Engine::new(spec.clone(), 1.0).unwrap(), &dir, &[Format::Jsonl, Format::Postgres], false).unwrap();
    let read = |t: &str| -> Vec<Value> { fs::read_to_string(dir.join(format!("{t}.jsonl"))).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect() };
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    for r in read("readings") {
        let v = r["value"].as_f64().unwrap();
        match r["kind"].as_str().unwrap() {
            "temperature" => assert!((-10.0..=45.0).contains(&v) && r["unit"] == "celsius", "{r}"),
            _ => assert!((60.0..=99.0).contains(&v) && r["unit"] == "percent", "{r}"),
        }
    }
    let folders = read("folders");
    for f in &folders {
        let below: i64 = folders.iter().filter(|c| c["inside"] == f["id"]).map(|c| n(&c["total_bytes"])).sum();
        assert_eq!(n(&f["total_bytes"]), n(&f["own_bytes"]) + below);
    }
    let (items, parts) = (read("items"), read("parts"));
    for i in &items {
        let below: i64 = parts.iter().filter(|p| p["whole"] == i["id"] && !p["part"].is_null()).map(|p| n(&p["qty"]) * n(&items[(n(&p["part"]) - 1) as usize]["grams"])).sum();
        assert_eq!(n(&i["grams"]), n(&i["own_grams"]) + below, "item {}", i["id"]);
    }
    assert_eq!(validate(&spec, &dir).unwrap()["violations"], 0);
    let _ = fs::remove_dir_all(dir);
}
