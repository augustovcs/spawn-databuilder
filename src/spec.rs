//! The spec is the only contract between Claude and the engine (ADR-003).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize, Serialize, Clone)]
pub struct Spec {
    pub version: u32,
    pub seed: u64,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub banks: BTreeMap<String, Vec<String>>,
    pub tables: Vec<Table>,
    #[serde(default)]
    pub faults: Faults,
}

fn default_locale() -> String {
    "en_US".into()
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Faults {
    #[serde(default)]
    pub null_rate: f64,
    #[serde(default)]
    pub duplicate_rate: f64,
    #[serde(default)]
    pub disorder_rate: f64,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per: Option<Per>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_if: Option<KeepIf>,
    pub fields: Vec<Field>,
    /// Optional JSON Schema (e.g. an OpenAPI component) checked by /validate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    /// Free notes: where each rule came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
}

/// Children generated per parent row.
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Per {
    /// Name of the `ref` field in this table that points at the parent.
    #[serde(rename = "ref")]
    pub ref_field: String,
    #[serde(default = "one")]
    pub min: u64,
    #[serde(default = "one")]
    pub max: u64,
    /// Probability that a parent has any children.
    #[serde(default = "one_f")]
    pub p: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Cond>,
    /// Shape of the child count between min and max: lognormal = mostly few, sometimes many.
    #[serde(default)]
    pub dist: Dist,
    /// Another [min, max] depending on a parent value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<PerBy>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct RangeBy {
    pub on: String,
    pub cases: BTreeMap<String, [f64; 2]>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Edges {
    pub table: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct PerBy {
    pub field: String,
    pub cases: BTreeMap<String, [u64; 2]>,
}

impl Per {
    /// Slots reserved for each parent.
    pub fn cap(&self) -> u64 {
        self.by.iter().flat_map(|b| b.cases.values()).map(|r| r[1]).fold(self.max, u64::max)
    }
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Latest {
    /// Time field of the looked-up table.
    pub by: String,
    /// Path in this row: pick the latest row not after it.
    pub until: String,
}

fn one() -> u64 {
    1
}
fn one_f() -> f64 {
    1.0
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct KeepIf {
    pub left: String,
    pub op: String,
    pub right: String,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Cond {
    pub field: String,
    #[serde(rename = "in")]
    pub values: Vec<Value>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Field {
    pub name: String,
    #[serde(flatten)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub null_rate: Option<f64>,
    /// Used by the engine (a key, a reference to copy from) and left out of every output.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Field is null unless the condition holds (state machines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_when: Option<Cond>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Spike {
    pub start: String,
    pub end: String,
    pub multiplier: f64,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    Id {
        #[serde(default)]
        prefix: String,
    },
    Serial,
    Const {
        value: Value,
    },
    Int {
        min: i64,
        max: i64,
        #[serde(default)]
        dist: Dist,
        /// Another [min, max] depending on a value of this row or a parent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<RangeBy>,
    },
    Float {
        min: f64,
        max: f64,
        #[serde(default = "two")]
        decimals: u32,
        #[serde(default)]
        dist: Dist,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<RangeBy>,
    },
    Bool {
        #[serde(default = "half")]
        p: f64,
    },
    Choice {
        values: Vec<Value>,
        #[serde(default)]
        weights: Vec<f64>,
    },
    FirstName,
    LastName,
    FullName,
    Email,
    Phone,
    Company,
    /// `#` becomes a digit, `?` a lowercase letter, `*` either.
    Pattern {
        pattern: String,
    },
    Text {
        bank: String,
        #[serde(default = "one")]
        min: u64,
        #[serde(default = "one")]
        max: u64,
        /// A path whose value picks the bank "<bank>:<value>", falling back to "<bank>".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    Timestamp {
        start: String,
        end: String,
        #[serde(default)]
        iso: bool,
        #[serde(default)]
        spikes: Vec<Spike>,
    },
    /// Another time field plus a random delay. Inherits its unix/iso format.
    After {
        from: String,
        min_secs: i64,
        max_secs: i64,
    },
    /// k-th child of a `per` table: from + k * step.
    Sequence {
        from: String,
        step_secs: i64,
    },
    Ref {
        table: String,
        #[serde(default)]
        dist: Dist,
        /// Pick a row after the one this other ref field points at (same table): no cycles, no self pairs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        above: Option<String>,
        /// Allows `table` to be this table: picks an earlier row (hierarchies). The first rows get null.
        #[serde(default)]
        earlier: bool,
    },
    /// Text built from other values: "SO{salesorderid:08}", "{firstname|slug}@example.com".
    Template {
        format: String,
    },
    /// The value of a different path depending on `on`.
    Switch {
        on: String,
        cases: BTreeMap<String, String>,
        #[serde(default)]
        default: Value,
    },
    /// Adds a field of the rows of `table` whose `by` ref points at this row.
    Sum {
        table: String,
        by: String,
        field: String,
        #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
        filter: Option<Cond>,
    },
    Count {
        table: String,
        by: String,
        #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
        filter: Option<Cond>,
    },
    /// `take` from a row of another table whose fields equal values of this row.
    Lookup {
        table: String,
        #[serde(rename = "match")]
        on: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        latest: Option<Latest>,
        take: String,
    },
    /// "/1/5/9/": the keys from the root down to this row, following a self ref.
    TreePath {
        parent: String,
    },
    /// This row's `field` plus the rollup of everything under it: children through a self ref
    /// (`parent`), or the parts listed in an edge table (`edges`), optionally times a quantity.
    Rollup {
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edges: Option<Edges>,
    },
    Copy {
        from: String,
    },
    /// Translates a parent value: {"paid": "succeeded"}. Unlisted values give `default`.
    Map {
        from: String,
        values: BTreeMap<String, Value>,
        #[serde(default)]
        default: Value,
    },
    /// Arguments are numbers or paths. Integers stay integers.
    Calc {
        op: String,
        args: Vec<Value>,
    },
    /// Part of a parent value; siblings never add up to more than it.
    Share {
        of: String,
        #[serde(default = "tenth")]
        min: f64,
        #[serde(default = "one_f")]
        max: f64,
    },
    List {
        of: Box<Kind>,
        #[serde(default)]
        min: u64,
        max: u64,
    },
}

fn two() -> u32 {
    2
}
fn half() -> f64 {
    0.5
}
fn tenth() -> f64 {
    0.1
}

#[derive(Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Dist {
    #[default]
    Uniform,
    Normal,
    Zipf,
    Lognormal,
}

impl Table {
    pub fn field(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }
    /// Primary key: first id/serial field.
    pub fn pk(&self) -> Option<usize> {
        self.fields.iter().position(|f| matches!(f.kind, Kind::Id { .. } | Kind::Serial))
    }
}

impl Spec {
    pub fn table(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|t| t.name == name)
    }

    /// Parses and checks. Unknown keys and unknown primitives are errors, never ignored.
    pub fn from_value(v: Value) -> Result<Spec, Vec<String>> {
        let spec: Spec = serde_json::from_value(v.clone()).map_err(|e| vec![e.to_string()])?;
        let mut errs = unknown_keys(&v, &serde_json::to_value(&spec).unwrap());
        errs.extend(spec.check());
        if errs.is_empty() { Ok(spec) } else { Err(errs) }
    }

    fn check(&self) -> Vec<String> {
        let mut e = vec![];
        if self.version != 1 {
            e.push("version must be 1".into());
        }
        if !["en_US", "pt_BR"].contains(&self.locale.as_str()) {
            e.push(format!("unknown locale '{}' (en_US, pt_BR)", self.locale));
        }
        let mut names = HashSet::new();
        for t in &self.tables {
            let tn = &t.name;
            if !ident(tn) || !names.insert(tn.to_lowercase()) {
                e.push(format!("table '{tn}': name must be unique, [A-Za-z0-9_]"));
            }
            if t.rows.is_some() == t.per.is_some() {
                e.push(format!("table '{tn}': set exactly one of rows or per"));
            }
            if t.pk().is_none() {
                e.push(format!("table '{tn}': needs an id or serial field"));
            }
            let mut fnames = HashSet::new();
            for f in &t.fields {
                if !f.name.split('.').all(ident) || !fnames.insert(f.name.to_lowercase()) {
                    e.push(format!("{tn}.{}: name must be unique, [A-Za-z0-9_.]", f.name));
                }
            }
            if let Some(p) = &t.per {
                match t.field(&p.ref_field).map(|i| &t.fields[i].kind) {
                    Some(Kind::Ref { table, .. }) if table != tn => {}
                    _ => e.push(format!("table '{tn}': per.ref must name a ref field to another table")),
                }
                let bad_case = p.by.iter().flat_map(|b| b.cases.values()).any(|r| r[0] > r[1] || r[1] > 1000);
                if bad_case || p.min > p.max || p.max == 0 || p.max > 1000 || !(0.05..=1.0).contains(&p.p) {
                    e.push(format!("table '{tn}': per needs min<=max, 1<=max<=1000, 0.05<=p<=1"));
                }
                if let (Some(c), Some(Kind::Ref { table, .. })) = (&p.when, t.field(&p.ref_field).map(|i| &t.fields[i].kind)) {
                    if self.table(table).and_then(|pt| self.tables[pt].field(&c.field)).is_none() {
                        e.push(format!("table '{tn}': per.when.field '{}' is not a field of '{table}'", c.field));
                    }
                }
            }
        }
        if !e.is_empty() {
            return e;
        }
        for (ti, t) in self.tables.iter().enumerate() {
            for (fi, f) in t.fields.iter().enumerate() {
                let at = format!("{}.{}", t.name, f.name);
                self.check_kind(ti, &f.kind, &at, &mut e);
                if let Some(c) = &f.only_when {
                    if t.field(&c.field).is_none_or(|i| i == fi) {
                        e.push(format!("{at}: only_when.field '{}' is not another field of this table", c.field));
                    }
                }
            }
            if let Some(k) = &t.keep_if {
                for p in [&k.left, &k.right] {
                    if self.resolve(ti, p).is_none() {
                        e.push(format!("{}: keep_if path '{p}' not found", t.name));
                    }
                }
                if !["lt", "le", "gt", "ge"].contains(&k.op.as_str()) {
                    e.push(format!("{}: keep_if.op must be lt, le, gt or ge", t.name));
                }
            }
        }
        if e.is_empty() {
            let mut done = HashSet::new();
            for ti in 0..self.tables.len() {
                for fi in 0..self.tables[ti].fields.len() {
                    if let Err(m) = self.acyclic((ti, fi), &mut vec![], &mut done) {
                        e.push(m);
                        return e;
                    }
                }
            }
        }
        e
    }

    fn check_kind(&self, ti: usize, kind: &Kind, at: &str, e: &mut Vec<String>) {
        let path = |p: &str, e: &mut Vec<String>| {
            if self.resolve(ti, p).is_none() {
                e.push(format!("{at}: path '{p}' not found"));
            }
        };
        if let Kind::Int { by: Some(r), .. } | Kind::Float { by: Some(r), .. } = kind {
            path(&r.on, e);
            if r.cases.is_empty() || r.cases.values().any(|c| c[0] > c[1]) {
                e.push(format!("{at}: by needs cases with [min, max], min <= max"));
            }
        }
        if let Kind::Text { by: Some(on), .. } = kind {
            path(on, e);
        }
        match kind {
            Kind::Int { min, max, dist, .. } => {
                if min > max || (*dist == Dist::Lognormal && *min <= 0) {
                    e.push(format!("{at}: needs min<=max (and min>0 for lognormal)"));
                }
            }
            Kind::Float { min, max, .. } if min > max => e.push(format!("{at}: min>max")),
            Kind::Choice { values, weights } => {
                if values.is_empty() || (!weights.is_empty() && weights.len() != values.len()) || weights.iter().any(|w| *w < 0.0) {
                    e.push(format!("{at}: values must be non-empty and weights match them"));
                }
            }
            Kind::Text { bank, min, max, .. } => {
                if self.banks.get(bank).is_none_or(|b| b.is_empty()) || min > max || *max > 100 {
                    e.push(format!("{at}: bank '{bank}' missing/empty, or bad min/max"));
                }
            }
            Kind::Timestamp { start, end, spikes, .. } => {
                let (a, b) = (parse_time(start), parse_time(end));
                if !matches!((a, b), (Some(a), Some(b)) if a < b) {
                    e.push(format!("{at}: start/end must be YYYY-MM-DD[THH:MM:SSZ] with start<end"));
                }
                for s in spikes {
                    if parse_time(&s.start).zip(parse_time(&s.end)).is_none_or(|(a, b)| a >= b) || s.multiplier < 1.0 {
                        e.push(format!("{at}: bad spike"));
                    }
                }
            }
            Kind::After { from, min_secs, max_secs } => {
                path(from, e);
                if min_secs > max_secs {
                    e.push(format!("{at}: min_secs>max_secs"));
                }
            }
            Kind::Sequence { from, .. } => {
                path(from, e);
                if self.tables[ti].per.is_none() {
                    e.push(format!("{at}: sequence only works in a per table"));
                }
            }
            Kind::Ref { table, above, earlier, .. } => {
                if self.table(table).is_none_or(|p| (p == ti) != *earlier) {
                    e.push(format!("{at}: ref points at another existing table, or at its own table with \"earlier\": true; got '{table}'"));
                }
                if let Some(a) = above {
                    let same = self.tables[ti].field(a).is_some_and(|i| matches!(&self.tables[ti].fields[i].kind, Kind::Ref { table: t, .. } if t == table));
                    if !same {
                        e.push(format!("{at}: above must name another ref field to '{table}'"));
                    }
                }
            }
            Kind::Template { format } => {
                for (p, mods) in placeholders(format) {
                    path(p, e);
                    for m in mods {
                        if !["lower", "upper", "slug", "xml"].contains(&m) && m.parse::<usize>().is_err() {
                            e.push(format!("{at}: unknown template modifier '{m}' (lower, upper, slug, xml, or a pad width)"));
                        }
                    }
                }
            }
            Kind::Switch { on, cases, .. } => {
                path(on, e);
                if cases.is_empty() {
                    e.push(format!("{at}: switch needs cases"));
                }
                cases.values().for_each(|p| path(p, e));
            }
            Kind::Sum { table, by, filter, .. } | Kind::Count { table, by, filter } => {
                let Some(child) = self.table(table) else {
                    e.push(format!("{at}: unknown table '{table}'"));
                    return;
                };
                let c = &self.tables[child];
                let points_here = c.field(by).is_some_and(|i| matches!(&c.fields[i].kind, Kind::Ref { table: t, .. } if *t == self.tables[ti].name));
                if !points_here {
                    e.push(format!("{at}: '{table}.{by}' must be a ref to '{}'", self.tables[ti].name));
                }
                if let Kind::Sum { field, .. } = kind {
                    if c.field(field).is_none() {
                        e.push(format!("{at}: '{table}' has no field '{field}'"));
                    }
                }
                if filter.as_ref().is_some_and(|w| c.field(&w.field).is_none()) {
                    e.push(format!("{at}: where.field is not a field of '{table}'"));
                }
            }
            Kind::Lookup { table, on, latest, take } => {
                let Some(target) = self.table(table).filter(|p| *p != ti) else {
                    e.push(format!("{at}: lookup needs another existing table, got '{table}'"));
                    return;
                };
                let has = |f: &String| self.tables[target].field(f).is_some();
                if on.is_empty() || !on.keys().all(has) || !has(take) || latest.as_ref().is_some_and(|l| !has(&l.by)) {
                    e.push(format!("{at}: match keys, take and latest.by must be fields of '{table}'"));
                }
                on.values().for_each(|p| path(p, e));
                if let Some(l) = latest {
                    path(&l.until, e);
                }
            }
            Kind::Rollup { field, parent, edges } => {
                let table = &self.tables[ti];
                if table.field(field).is_none_or(|i| matches!(table.fields[i].kind, Kind::Rollup { .. })) {
                    e.push(format!("{at}: rollup.field must be another field of this table"));
                }
                let to_self = |t: &Table, f: &str| t.field(f).is_some_and(|i| matches!(&t.fields[i].kind, Kind::Ref { table: x, .. } if *x == table.name));
                match (parent, edges) {
                    (Some(p), None) => {
                        if !table.field(p).is_some_and(|i| matches!(&table.fields[i].kind, Kind::Ref { earlier: true, .. })) {
                            e.push(format!("{at}: rollup.parent must be a ref with \"earlier\": true"));
                        }
                    }
                    (None, Some(g)) => {
                        let ok = self.table(&g.table).is_some_and(|t| {
                            let c = &self.tables[t];
                            let ordered = c.field(&g.to).is_some_and(|i| matches!(&c.fields[i].kind, Kind::Ref { above: Some(a), .. } if *a == g.from));
                            to_self(c, &g.from) && to_self(c, &g.to) && ordered && g.times.as_ref().is_none_or(|q| c.field(q).is_some())
                        });
                        if !ok {
                            e.push(format!("{at}: edges needs two refs to this table, `to` with \"above\": `from`, and an existing `times` field"));
                        }
                    }
                    _ => e.push(format!("{at}: rollup takes exactly one of parent or edges")),
                }
            }
            Kind::TreePath { parent } => {
                let ok = self.tables[ti].field(parent).is_some_and(|i| matches!(&self.tables[ti].fields[i].kind, Kind::Ref { earlier: true, .. }));
                if !ok {
                    e.push(format!("{at}: tree_path.parent must be a ref with \"earlier\": true"));
                }
            }
            Kind::Copy { from } => path(from, e),
            Kind::Map { from, values, .. } => {
                path(from, e);
                if values.is_empty() {
                    e.push(format!("{at}: map needs values"));
                }
            }
            Kind::Calc { op, args } => {
                if !["add", "sub", "mul", "div", "min", "max"].contains(&op.as_str()) || args.is_empty() {
                    e.push(format!("{at}: calc op must be add, sub, mul, div, min or max, with args"));
                }
                for a in args {
                    match a {
                        Value::String(p) => path(p, e),
                        Value::Number(_) => {}
                        _ => e.push(format!("{at}: calc args are numbers or paths")),
                    }
                }
            }
            Kind::Share { of, min, max } => {
                path(of, e);
                if !(0.0..=1.0).contains(min) || !(*min..=1.0).contains(max) {
                    e.push(format!("{at}: share needs 0<=min<=max<=1"));
                }
            }
            Kind::List { of, min, max } => {
                if min > max || *max > 1000 {
                    e.push(format!("{at}: bad list size"));
                }
                if matches!(**of, Kind::Id { .. } | Kind::Serial | Kind::Share { .. } | Kind::Sequence { .. }) {
                    e.push(format!("{at}: this primitive cannot be a list item"));
                }
                self.check_kind(ti, of, at, e);
            }
            _ => {}
        }
    }

    /// "field" or "ref_field.field" (any depth). Exact field names win, so "a.b" can be a nested field.
    pub fn resolve(&self, ti: usize, path: &str) -> Option<Vec<(usize, usize)>> {
        if let Some(fi) = self.tables[ti].field(path) {
            return Some(vec![(ti, fi)]);
        }
        for (i, _) in path.match_indices('.') {
            let Some(fi) = self.tables[ti].field(&path[..i]) else { continue };
            let Kind::Ref { table, .. } = &self.tables[ti].fields[fi].kind else { continue };
            let mut rest = self.resolve(self.table(table)?, &path[i + 1..])?;
            rest.insert(0, (ti, fi));
            return Some(rest);
        }
        None
    }

    /// (table, field) pairs a field's value depends on. A table's existence depends on its per/keep_if.
    fn deps(&self, (ti, fi): (usize, usize)) -> Vec<(usize, usize)> {
        let t = &self.tables[ti];
        let f = &t.fields[fi];
        let mut out = vec![];
        let add = |p: &str, out: &mut Vec<(usize, usize)>| out.extend(self.resolve(ti, p).unwrap_or_default());
        fn walk<'a>(k: &'a Kind, paths: &mut Vec<&'a str>) {
            match k {
                Kind::After { from, .. } | Kind::Sequence { from, .. } | Kind::Copy { from } | Kind::Map { from, .. } => paths.push(from),
                Kind::Share { of, .. } => paths.push(of),
                Kind::Calc { args, .. } => paths.extend(args.iter().filter_map(Value::as_str)),
                Kind::List { of, .. } => walk(of, paths),
                _ => {}
            }
        }
        let mut paths = vec![];
        walk(&f.kind, &mut paths);
        for p in paths {
            add(p, &mut out);
        }
        // fields of other tables an aggregate or a lookup reads
        let of = |table: &str, names: &[&str], out: &mut Vec<(usize, usize)>| {
            if let Some(o) = self.table(table) {
                out.extend(names.iter().filter_map(|n| self.tables[o].field(n)).map(|i| (o, i)));
                out.extend(self.tables[o].pk().map(|k| (o, k)));
            }
        };
        match &f.kind {
            Kind::Template { format } => placeholders(format).iter().for_each(|(p, _)| add(p, &mut out)),
            Kind::Switch { on, cases, .. } => {
                add(on, &mut out);
                cases.values().for_each(|p| add(p, &mut out));
            }
            Kind::Sum { table, by, field, filter } => {
                let mut names = vec![by.as_str(), field.as_str()];
                names.extend(filter.as_ref().map(|w| w.field.as_str()));
                of(table, &names, &mut out);
            }
            Kind::Count { table, by, filter } => {
                let mut names = vec![by.as_str()];
                names.extend(filter.as_ref().map(|w| w.field.as_str()));
                of(table, &names, &mut out);
            }
            Kind::Lookup { table, on, latest, take } => {
                let mut names: Vec<&str> = on.keys().map(String::as_str).collect();
                names.push(take);
                names.extend(latest.as_ref().map(|l| l.by.as_str()));
                of(table, &names, &mut out);
                on.values().for_each(|p| add(p, &mut out));
                if let Some(l) = latest {
                    add(&l.until, &mut out);
                }
            }
            Kind::TreePath { parent } => add(parent, &mut out),
            Kind::Int { by: Some(r), .. } | Kind::Float { by: Some(r), .. } => add(&r.on, &mut out),
            Kind::Text { by: Some(on), .. } => add(on, &mut out),
            Kind::Rollup { field, parent, edges } => {
                add(field, &mut out);
                if let Some(p) = parent {
                    add(p, &mut out);
                }
                if let Some(g) = edges {
                    let mut names = vec![g.from.as_str(), g.to.as_str()];
                    names.extend(g.times.as_deref());
                    of(&g.table, &names, &mut out);
                }
            }
            Kind::Ref { above: Some(a), .. } => add(a, &mut out),
            _ => {}
        }
        if let Some(c) = &f.only_when {
            add(&c.field, &mut out);
        }
        let mut kind = &f.kind;
        while let Kind::List { of, .. } = kind {
            kind = of;
        }
        if let Kind::Ref { table, .. } = kind {
            if let Some(pt) = self.table(table) {
                let p = &self.tables[pt];
                out.extend(p.pk().map(|k| (pt, k)));
                // which parent rows exist depends on the parent's per/keep_if
                if let Some(per) = &p.per {
                    out.extend(p.field(&per.ref_field).map(|k| (pt, k)));
                }
            }
        }
        if t.pk() == Some(fi) {
            if let Some(k) = &t.keep_if {
                add(&k.left, &mut out);
                add(&k.right, &mut out);
                out.retain(|n| *n != (ti, fi));
            }
        }
        if let Some(per) = &t.per {
            if per.ref_field == f.name {
                if let (Some(c), Kind::Ref { table, .. }) = (&per.when, &f.kind) {
                    if let Some(pt) = self.table(table) {
                        out.extend(self.tables[pt].field(&c.field).map(|i| (pt, i)));
                    }
                }
            }
        }
        out
    }

    fn acyclic(&self, node: (usize, usize), stack: &mut Vec<(usize, usize)>, done: &mut HashSet<(usize, usize)>) -> Result<(), String> {
        if done.contains(&node) {
            return Ok(());
        }
        if stack.contains(&node) {
            let t = &self.tables[node.0];
            return Err(format!("cycle through {}.{}", t.name, t.fields[node.1].name));
        }
        stack.push(node);
        for d in self.deps(node) {
            self.acyclic(d, stack, done)?;
        }
        stack.pop();
        done.insert(node);
        Ok(())
    }
}

/// `{path|mod|mod}` or `{path:08}` inside a template.
pub fn placeholders(format: &str) -> Vec<(&str, Vec<&str>)> {
    format
        .split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}'))
        .map(|(inside, _)| {
            let mut parts = inside.split(['|', ':']);
            (parts.next().unwrap_or(""), parts.collect())
        })
        .collect()
}

fn ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn parse_time(s: &str) -> Option<i64> {
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
    }
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

/// Keys present in the input but dropped by parsing are typos.
fn unknown_keys(input: &Value, parsed: &Value) -> Vec<String> {
    fn walk(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                for (k, v) in a {
                    match b.get(k) {
                        Some(w) => walk(v, w, &format!("{at}.{k}"), out),
                        // null is how an absent Option is written
                        None if v.is_null() || (k == "hidden" && v == &Value::Bool(false)) => {}
                        None => out.push(format!("unknown key {at}.{k}")),
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                for (i, (v, w)) in a.iter().zip(b).enumerate() {
                    walk(v, w, &format!("{at}[{i}]"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(input, parsed, "spec", &mut out);
    out
}
