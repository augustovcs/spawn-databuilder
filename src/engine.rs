//! Every value is a pure function of (seed, table, slot, field). No state between rows,
//! so generation is parallel, reproducible, and any parent value can be recomputed on demand.

use crate::spec::{parse_time, Cond, Dist, Edges, Kind, RangeBy, Spec, Spike};
use rayon::prelude::*;
use std::collections::HashMap;
use serde_json::{Number, Value};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// SplitMix64, written here so the stream can never change under a dependency update.
pub struct Rng(u64);

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

impl Rng {
    pub fn new(parts: &[u64]) -> Self {
        Rng(parts.iter().fold(0x9e3779b97f4a7c15, |h, p| mix(h ^ p).wrapping_add(0x9e3779b97f4a7c15)))
    }
    pub fn u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        mix(self.0)
    }
    pub fn f64(&mut self) -> f64 {
        (self.u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in 0..n.
    pub fn below(&mut self, n: u64) -> u64 {
        ((self.u64() as u128 * n.max(1) as u128) >> 64) as u64
    }
    pub fn range(&mut self, min: i64, max: i64) -> i64 {
        min.wrapping_add(self.below((max as i128 - min as i128 + 1) as u64) as i64)
    }
    /// Position in [0,1) shaped by the distribution.
    fn shaped(&mut self, d: Dist) -> f64 {
        match d {
            Dist::Normal | Dist::Lognormal => (self.f64() + self.f64() + self.f64()) / 3.0,
            _ => self.f64(),
        }
    }
    fn index(&mut self, n: u64, d: Dist) -> u64 {
        match d {
            // log-uniform: rank k has probability ~ 1/k, so a few parents get most children
            Dist::Zipf => ((n as f64 + 1.0).powf(self.f64()) as u64).saturating_sub(1),
            _ => (self.shaped(d) * n as f64) as u64,
        }
        .min(n.saturating_sub(1))
    }
}

// Salts keep independent decisions on the same cell independent.
const VALUE: u64 = 1;
const NULL: u64 = 2;
const CHILDREN: u64 = 3;
pub const FAULT: u64 = 4;

/// Name lists taken from Faker (src/data/NOTICE.txt).
fn names(br: bool) -> (&'static [&'static str], &'static [&'static str]) {
    static LISTS: OnceLock<[Vec<&str>; 4]> = OnceLock::new();
    let l = LISTS.get_or_init(|| {
        [include_str!("data/first_en.txt"), include_str!("data/last_en.txt"), include_str!("data/first_br.txt"), include_str!("data/last_br.txt")]
            .map(|text| text.lines().collect())
    });
    if br { (&l[2], &l[3]) } else { (&l[0], &l[1]) }
}

const COMPANY: &[&str] = &["Atlas", "Boreal", "Cobalt", "Delta", "Ember", "Fjord", "Granite", "Harbor", "Iris", "Juniper", "Krypton", "Lumen", "Meridian", "Nimbus", "Orchid", "Pylon", "Quartz", "Raven", "Summit", "Tundra"];
const SUFFIX: &[&str] = &["Labs", "Systems", "Foods", "Logistics", "Studio", "Partners", "Digital", "Supply", "Works", "Group"];

fn pick<'a>(r: &mut Rng, list: &'a [&'a str]) -> &'a str {
    list[r.below(list.len() as u64) as usize]
}

fn ascii(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

pub fn float(x: f64) -> Value {
    Number::from_f64(x).map_or(Value::Null, Value::Number)
}

pub fn iso(ts: i64) -> Value {
    chrono::DateTime::from_timestamp(ts, 0).map_or(Value::Null, |d| Value::String(d.format("%Y-%m-%dT%H:%M:%SZ").to_string()))
}

/// Unix seconds or ISO string back to seconds.
pub fn as_time(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(parse_time))
}

pub struct Engine {
    pub spec: Spec,
    /// Slots per table: rows, or parent slots * per.max. Some slots are empty.
    pub slots: Vec<u64>,
    /// Rows before each stride, filled only for `serial` keys in tables with empty slots.
    before: Vec<OnceLock<Vec<u64>>>,
    /// Built on first use, one per sum/count and per lookup field.
    totals: HashMap<(usize, usize), OnceLock<Totals>>,
    indexes: HashMap<(usize, usize), OnceLock<Index>>,
    id: u64,
}

static ENGINES: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The last child counts of this thread, by table: (engine, parent slot, count). Neighbouring
    /// slots ask for the same parent over and over, and most of them are empty.
    static COUNTS: RefCell<Vec<(u64, u64, u64)>> = const { RefCell::new(Vec::new()) };
}

/// Per parent slot.
struct Totals {
    values: Vec<f64>,
    whole: bool,
}

/// Match key -> (time, slot), sorted.
type Index = HashMap<String, Vec<(i64, u64)>>;

impl Engine {
    /// `scale` multiplies the row count of root tables.
    pub fn new(spec: Spec, scale: f64) -> Result<Engine, String> {
        let mut slots = vec![None; spec.tables.len()];
        fn count(spec: &Spec, t: usize, scale: f64, slots: &mut Vec<Option<u64>>) -> Option<u64> {
            if let Some(n) = slots[t] {
                return Some(n);
            }
            let table = &spec.tables[t];
            let n = match &table.per {
                None => (table.rows.unwrap_or(0) as f64 * scale).round().max(1.0) as u64,
                Some(p) => {
                    let Kind::Ref { table: parent, .. } = &table.fields[table.field(&p.ref_field)?].kind else { return None };
                    count(spec, spec.table(parent)?, scale, slots)?.checked_mul(p.cap())?
                }
            };
            slots[t] = Some(n);
            Some(n)
        }
        for t in 0..spec.tables.len() {
            count(&spec, t, scale, &mut slots).filter(|n| *n <= 2_000_000_000).ok_or("too many rows (limit 2e9 slots per table)")?;
        }
        let before = spec.tables.iter().map(|_| OnceLock::new()).collect();
        let fields = |wanted: fn(&Kind) -> bool| {
            spec.tables.iter().enumerate().flat_map(move |(t, table)| table.fields.iter().enumerate().filter(move |(_, f)| wanted(&f.kind)).map(move |(f, _)| (t, f)))
        };
        let totals = fields(|k| matches!(k, Kind::Sum { .. } | Kind::Count { .. } | Kind::Rollup { .. })).map(|k| (k, OnceLock::new())).collect();
        let indexes = fields(|k| matches!(k, Kind::Lookup { .. })).map(|k| (k, OnceLock::new())).collect();
        Ok(Engine { slots: slots.into_iter().map(Option::unwrap).collect(), spec, before, totals, indexes, id: ENGINES.fetch_add(1, Ordering::Relaxed) })
    }

    fn rng(&self, t: usize, slot: u64, f: usize, salt: u64) -> Rng {
        Rng::new(&[self.spec.seed, t as u64, slot, f as u64, salt])
    }

    /// Parent slot and child position for a `per` table.
    fn parent_of(&self, t: usize, slot: u64) -> Option<(usize, u64, u64)> {
        let per = self.spec.tables[t].per.as_ref()?;
        let fi = self.spec.tables[t].field(&per.ref_field)?;
        let Kind::Ref { table, .. } = &self.spec.tables[t].fields[fi].kind else { return None };
        let cap = per.cap();
        Some((self.spec.table(table)?, slot / cap, slot % cap))
    }

    /// How many children parent `ps` has in `per` table `t`.
    pub fn children(&self, t: usize, ps: u64) -> u64 {
        if let Some(n) = COUNTS.with_borrow(|c| c.get(t).filter(|e| e.0 == self.id && e.1 == ps).map(|e| e.2)) {
            return n;
        }
        let n = self.count_children(t, ps);
        COUNTS.with_borrow_mut(|c| {
            if c.len() <= t {
                c.resize(t + 1, (0, 0, 0));
            }
            c[t] = (self.id, ps, n);
        });
        n
    }

    fn count_children(&self, t: usize, ps: u64) -> u64 {
        let per = self.spec.tables[t].per.as_ref().expect("per table");
        let (pt, _, _) = self.parent_of(t, ps * per.cap()).expect("parent");
        if !self.exists(pt, ps) {
            return 0;
        }
        if let Some(c) = &per.when {
            let fi = self.spec.tables[pt].field(&c.field).expect("checked");
            if !c.values.contains(&self.value(pt, ps, fi)) {
                return 0;
            }
        }
        let mut r = self.rng(t, ps, 0, CHILDREN);
        if r.f64() >= per.p {
            return 0;
        }
        let case = per.by.as_ref().and_then(|b| {
            let fi = self.spec.tables[pt].field(&b.field)?;
            b.cases.get(&plain(&self.value(pt, ps, fi)))
        });
        let [min, max] = case.copied().unwrap_or([per.min, per.max]);
        let span = max - min + 1;
        min + match per.dist {
            Dist::Uniform => r.below(span),
            Dist::Lognormal => (r.f64().powi(3) * span as f64) as u64,
            d => r.index(span, d),
        }
    }

    pub fn exists(&self, t: usize, slot: u64) -> bool {
        if let Some((_, ps, k)) = self.parent_of(t, slot) {
            if k >= self.children(t, ps) {
                return false;
            }
        }
        let Some(keep) = &self.spec.tables[t].keep_if else { return true };
        let (l, r) = (self.path(t, slot, &keep.left), self.path(t, slot, &keep.right));
        // a null bound means "no bound": not canceled yet
        let (Some(l), Some(r)) = (num(&l), num(&r)) else { return true };
        match keep.op.as_str() {
            "lt" => l < r,
            "le" => l <= r,
            "gt" => l > r,
            _ => l >= r,
        }
    }

    /// `f` over every row of a table, skipping the empty slots of `per` tables. Parallel only when
    /// called from outside the thread pool: a rayon job inside get_or_init on a pool thread could deadlock.
    fn scan<T: Send>(&self, t: usize, f: impl Fn(u64) -> Option<T> + Sync) -> Vec<T> {
        let per = self.spec.tables[t].per.as_ref();
        let (groups, cap) = per.map_or((self.slots[t], 1), |p| (self.slots[t] / p.cap(), p.cap()));
        let keep = self.spec.tables[t].keep_if.is_some();
        let of_group = |g: u64| {
            let n = if per.is_some() { self.children(t, g) } else { 1 };
            (0..n).map(move |k| g * cap + k).filter(|s| !keep || self.exists(t, *s)).filter_map(&f).collect::<Vec<T>>()
        };
        if rayon::current_thread_index().is_none() {
            (0..groups as usize).into_par_iter().with_min_len(256).flat_map_iter(|g| of_group(g as u64)).collect()
        } else {
            (0..groups).flat_map(of_group).collect()
        }
    }

    /// Builds the sums, rollups and lookup indexes up front, children before parents, so each one
    /// uses every core. Call it from outside the thread pool.
    pub fn prepare(&self, parents_first: &[usize]) {
        for &t in parents_first.iter().rev() {
            for (f, field) in self.spec.tables[t].fields.iter().enumerate() {
                if matches!(field.kind, Kind::Sum { .. } | Kind::Count { .. } | Kind::Rollup { .. }) {
                    self.totals(t, f);
                }
            }
        }
        for &t in parents_first {
            for (f, field) in self.spec.tables[t].fields.iter().enumerate() {
                if matches!(field.kind, Kind::Lookup { .. }) {
                    self.index(t, f);
                }
            }
        }
    }

    /// Position of a row among the rows that exist, so serial keys have no gaps.
    fn ordinal(&self, t: usize, slot: u64) -> u64 {
        let table = &self.spec.tables[t];
        if table.per.is_none() && table.keep_if.is_none() {
            return slot;
        }
        // a per table without keep_if only needs the child count of each parent
        let by_parent = table.per.is_some() && table.keep_if.is_none();
        let stride = table.per.as_ref().map_or(64, |p| p.cap());
        let count = |a: u64, b: u64| (a..b).filter(|s| self.exists(t, *s)).count() as u64;
        // sequential on purpose: a rayon job inside get_or_init could deadlock
        let before = self.before[t].get_or_init(|| {
            let mut total = 0;
            (0..self.slots[t].div_ceil(stride))
                .map(|i| {
                    let start = total;
                    total += if by_parent { self.children(t, i) } else { count(i * stride, ((i + 1) * stride).min(self.slots[t])) };
                    start
                })
                .collect()
        });
        before[(slot / stride) as usize] + if by_parent { slot % stride } else { count(slot / stride * stride, slot) }
    }

    /// Follows "ref.ref.field". Null anywhere gives null.
    pub fn path(&self, t: usize, slot: u64, path: &str) -> Value {
        let hops = self.spec.resolve(t, path).expect("checked path");
        let mut slot = slot;
        for (i, &(t, f)) in hops.iter().enumerate() {
            if i == hops.len() - 1 {
                return self.value(t, slot, f);
            }
            match self.target(t, slot, f) {
                Some(s) if !self.value(t, slot, f).is_null() => slot = s,
                _ => return Value::Null,
            }
        }
        Value::Null
    }

    /// Parent slot a ref field points at.
    fn target(&self, t: usize, slot: u64, f: usize) -> Option<u64> {
        let Kind::Ref { table, dist, above, earlier } = &self.spec.tables[t].fields[f].kind else { return None };
        if let Some((_, ps, _)) = self.parent_of(t, slot) {
            if self.spec.tables[t].per.as_ref()?.ref_field == self.spec.tables[t].fields[f].name {
                return Some(ps);
            }
        }
        let mut r = self.rng(t, slot, f, VALUE);
        let p = self.spec.table(table)?;
        // the first existing slot at or after `from`, below `end`
        let after = |from: u64, end: u64| (from..end.min(from + 10_000)).find(|s| self.exists(p, *s));
        if *earlier {
            // one in ten rows starts a new tree
            if slot == 0 || r.f64() < 0.1 {
                return None;
            }
            return after(r.below(slot), slot);
        }
        if let Some(a) = above {
            let floor = self.target(t, slot, self.spec.tables[t].field(a)?)? + 1;
            let n = self.slots[p];
            return if floor < n { after(floor + r.below(n - floor), n).or_else(|| after(floor, n)) } else { None };
        }
        self.pick_row(p, *dist, &mut r)
    }

    fn totals(&self, t: usize, f: usize) -> &Totals {
        self.totals[&(t, f)].get_or_init(|| match &self.spec.tables[t].fields[f].kind {
            Kind::Sum { table, by, field, filter } => self.group(t, table, by, Some(field), filter),
            Kind::Count { table, by, filter } => self.group(t, table, by, None, filter),
            Kind::Rollup { field, parent, edges } => self.rollup(t, field, parent.as_deref(), edges.as_ref()),
            _ => unreachable!("only sum, count and rollup have totals"),
        })
    }

    /// sum and count: one number per parent slot.
    fn group(&self, t: usize, table: &str, by: &str, field: Option<&str>, filter: &Option<Cond>) -> Totals {
        let child = self.spec.table(table).expect("checked");
        let col = |n: &str| self.spec.tables[child].field(n).expect("checked");
        let (by, field) = (col(by), field.map(col));
        let rows = self.scan(child, |s| {
            if filter.as_ref().is_some_and(|w| !w.values.contains(&self.value(child, s, col(&w.field)))) {
                return None;
            }
            let parent = self.target(child, s, by).filter(|_| !self.value(child, s, by).is_null())?;
            let v = field.map_or_else(|| Value::from(1), |f| self.value(child, s, f));
            Some((parent, v.as_f64().unwrap_or(0.0), v.is_i64() || v.is_null()))
        });
        let mut totals = Totals { values: vec![0.0; self.slots[t] as usize], whole: true };
        for (parent, x, whole) in rows {
            totals.values[parent as usize] += x;
            totals.whole &= whole;
        }
        totals
    }

    /// Each row's own value plus everything under it. A child always sits in a later slot than its
    /// parent, so one pass from the last slot to the first is enough.
    fn rollup(&self, t: usize, field: &str, parent: Option<&str>, edges: Option<&Edges>) -> Totals {
        let col = self.spec.tables[t].field(field).expect("checked");
        let own = self.scan(t, |s| {
            let v = self.value(t, s, col);
            Some((s, v.as_f64().unwrap_or(0.0), v.is_i64() || v.is_null()))
        });
        let mut totals = Totals { values: vec![0.0; self.slots[t] as usize], whole: true };
        for &(s, x, whole) in &own {
            totals.values[s as usize] = x;
            totals.whole &= whole;
        }
        // (above, below, quantity)
        let mut links: Vec<(u64, u64, f64)> = match (parent, edges) {
            (Some(p), _) => {
                let p = self.spec.tables[t].field(p).expect("checked");
                self.scan(t, |s| self.target(t, s, p).map(|up| (up, s, 1.0)))
            }
            (None, Some(g)) => {
                let e = self.spec.table(&g.table).expect("checked");
                let at = |n: &str| self.spec.tables[e].field(n).expect("checked");
                let (from, to, times) = (at(&g.from), at(&g.to), g.times.as_deref().map(at));
                self.scan(e, |s| {
                    let (up, down) = (self.target(e, s, from)?, self.target(e, s, to)?);
                    let n = times.map_or(1.0, |q| self.value(e, s, q).as_f64().unwrap_or(0.0));
                    Some((up, down, n))
                })
            }
            _ => vec![],
        };
        links.sort_unstable_by_key(|l| std::cmp::Reverse(l.0));
        for (up, down, n) in links {
            totals.values[up as usize] += n * totals.values[down as usize];
        }
        totals
    }

    fn index(&self, t: usize, f: usize) -> &Index {
        self.indexes[&(t, f)].get_or_init(|| {
            let Kind::Lookup { table, on, latest, .. } = &self.spec.tables[t].fields[f].kind else { return Index::new() };
            let target = self.spec.table(table).expect("checked");
            let col = |n: &str| self.spec.tables[target].field(n).expect("checked");
            let rows = self.scan(target, |s| {
                let key: Vec<String> = on.keys().map(|k| plain(&self.value(target, s, col(k)))).collect();
                let time = latest.as_ref().and_then(|l| num(&self.value(target, s, col(&l.by)))).unwrap_or(0.0) as i64;
                Some((key.join("\u{1}"), (time, s)))
            });
            let mut index = Index::new();
            for (key, row) in rows {
                index.entry(key).or_default().push(row);
            }
            index.values_mut().for_each(|rows| rows.sort_unstable());
            index
        })
    }

    fn lookup(&self, t: usize, slot: u64, f: usize, r: &mut Rng) -> Value {
        let Kind::Lookup { table, on, latest, take } = &self.spec.tables[t].fields[f].kind else { return Value::Null };
        let target = self.spec.table(table).expect("checked");
        let take = self.spec.tables[target].field(take).expect("checked");
        let key: Vec<String> = on.values().map(|p| plain(&self.path(t, slot, p))).collect();
        let Some(rows) = self.index(t, f).get(&key.join("\u{1}")) else { return Value::Null };
        let pick = match latest {
            // the newest row not after `until`, or the oldest when all are later
            Some(l) => {
                let until = num(&self.path(t, slot, &l.until)).map_or(i64::MAX, |v| v as i64);
                rows[rows.partition_point(|row| row.0 <= until).saturating_sub(1)].1
            }
            None => rows[r.below(rows.len() as u64) as usize].1,
        };
        self.value(target, pick, take)
    }

    /// An existing slot of table `p`. Probes forward past empty slots.
    fn pick_row(&self, p: usize, dist: Dist, r: &mut Rng) -> Option<u64> {
        let n = self.slots[p];
        let start = r.index(n, dist);
        (0..n.min(10_000)).map(|i| (start + i) % n).find(|s| self.exists(p, *s))
    }

    pub fn value(&self, t: usize, slot: u64, f: usize) -> Value {
        let field = &self.spec.tables[t].fields[f];
        if let Some(c) = &field.only_when {
            let other = self.spec.tables[t].field(&c.field).expect("checked");
            if !c.values.contains(&self.value(t, slot, other)) {
                return Value::Null;
            }
        }
        if field.null_rate.is_some_and(|p| self.rng(t, slot, f, NULL).f64() < p) {
            return Value::Null;
        }
        if matches!(field.kind, Kind::Ref { .. }) {
            let target = self.target(t, slot, f);
            return self.pk_of(&field.kind, target);
        }
        let mut r = self.rng(t, slot, f, VALUE);
        self.make(t, slot, f, &field.kind, &mut r)
    }

    fn pk_of(&self, kind: &Kind, slot: Option<u64>) -> Value {
        let Kind::Ref { table, .. } = kind else { return Value::Null };
        let p = self.spec.table(table).expect("checked");
        match (slot, self.spec.tables[p].pk()) {
            (Some(s), Some(k)) => self.value(p, s, k),
            _ => Value::Null,
        }
    }

    fn range_of(&self, t: usize, slot: u64, by: &Option<RangeBy>, default: [f64; 2]) -> [f64; 2] {
        by.as_ref().and_then(|b| b.cases.get(&plain(&self.path(t, slot, &b.on))).copied()).unwrap_or(default)
    }

    fn make(&self, t: usize, slot: u64, f: usize, kind: &Kind, r: &mut Rng) -> Value {
        let br = self.spec.locale == "pt_BR";
        let (first, last) = names(br);
        match kind {
            // mix() is a bijection on u64, so ids never collide inside a table
            Kind::Id { prefix } => Value::String(format!("{prefix}{:016x}", mix(slot ^ Rng::new(&[self.spec.seed, t as u64]).u64()))),
            Kind::Serial => Value::from(self.ordinal(t, slot) + 1),
            Kind::Const { value } => value.clone(),
            Kind::Int { min, max, dist, by } => {
                let [lo, hi] = self.range_of(t, slot, by, [*min as f64, *max as f64]);
                let (min, max) = (lo as i64, hi as i64);
                Value::from(match dist {
                    Dist::Lognormal if min > 0 => ((min as f64) * (max as f64 / min as f64).powf(r.shaped(*dist))).round() as i64,
                    Dist::Zipf | Dist::Normal => min + r.index((max - min) as u64 + 1, *dist) as i64,
                    _ => r.range(min, max),
                })
            }
            Kind::Float { min, max, decimals, dist, by } => {
                let [min, max] = self.range_of(t, slot, by, [*min, *max]);
                let x = min + r.shaped(*dist) * (max - min);
                let m = 10f64.powi(*decimals as i32);
                float((x * m).round() / m)
            }
            Kind::Bool { p } => Value::Bool(r.f64() < *p),
            Kind::Choice { values, weights } => {
                let i = if weights.is_empty() {
                    r.below(values.len() as u64) as usize
                } else {
                    let mut x = r.f64() * weights.iter().sum::<f64>();
                    weights.iter().position(|w| {
                        x -= w;
                        x < 0.0
                    }).unwrap_or(values.len() - 1)
                };
                values[i].clone()
            }
            Kind::FirstName => Value::from(pick(r, first)),
            Kind::LastName => Value::from(pick(r, last)),
            // a middle initial in some names, so a large table does not repeat itself
            Kind::FullName => {
                let (a, z) = (pick(r, first), pick(r, last));
                let middle = if r.f64() < 0.3 { format!(" {}.", (b'A' + r.below(26) as u8) as char) } else { String::new() };
                Value::String(format!("{a}{middle} {z}"))
            }
            // reserved domain (RFC 2606) and the slot keeps addresses unique
            Kind::Email => Value::String(format!("{}.{}{slot}@example.com", ascii(pick(r, first)), ascii(pick(r, last)))),
            // 555-01xx is reserved for fiction; 00 is not a Brazilian area code
            Kind::Phone => Value::String(if br {
                format!("+55009{:08}", r.below(100_000_000))
            } else {
                format!("+1{}55501{:02}", r.range(200, 989), r.below(100))
            }),
            Kind::Company => Value::String(format!("{} {}", pick(r, COMPANY), pick(r, SUFFIX))),
            Kind::Pattern { pattern } => Value::String(pattern.chars().map(|c| match c {
                '#' => (b'0' + r.below(10) as u8) as char,
                '?' => (b'a' + r.below(26) as u8) as char,
                '*' => char::from_digit(r.below(36) as u32, 36).unwrap(),
                c => c,
            }).collect()),
            Kind::Text { bank, min, max, by } => {
                let chosen = by.as_ref().and_then(|p| self.spec.banks.get(&format!("{bank}:{}", plain(&self.path(t, slot, p))))).filter(|b| !b.is_empty());
                let b = chosen.unwrap_or_else(|| &self.spec.banks[bank]);
                let n = r.range(*min as i64, *max as i64);
                Value::String((0..n).map(|_| b[r.below(b.len() as u64) as usize].as_str()).collect::<Vec<_>>().join(" "))
            }
            Kind::Timestamp { start, end, iso: as_iso, spikes } => {
                let ts = spread(parse_time(start).unwrap(), parse_time(end).unwrap(), spikes, r.f64());
                if *as_iso { iso(ts) } else { Value::from(ts) }
            }
            Kind::After { from, min_secs, max_secs } => {
                let delay = r.range(*min_secs, *max_secs);
                shift(&self.path(t, slot, from), delay)
            }
            Kind::Sequence { from, step_secs } => {
                let k = self.parent_of(t, slot).map_or(0, |p| p.2);
                shift(&self.path(t, slot, from), *step_secs * k as i64)
            }
            Kind::Template { format } => {
                let mut out = String::new();
                let mut rest = format.as_str();
                while let Some((text, tail)) = rest.split_once('{') {
                    let Some((inside, tail)) = tail.split_once('}') else { break };
                    out.push_str(text);
                    let mut parts = inside.split(['|', ':']);
                    let value = self.path(t, slot, parts.next().unwrap_or(""));
                    let mut piece = if value.is_null() { String::new() } else { plain(&value) };
                    for m in parts {
                        piece = match m {
                            "lower" => piece.to_lowercase(),
                            "upper" => piece.to_uppercase(),
                            "slug" => ascii(&piece).chars().filter(char::is_ascii_alphanumeric).collect(),
                            "xml" => piece.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
                            width => format!("{piece:0>w$}", w = width.parse().unwrap_or(0)),
                        };
                    }
                    out.push_str(&piece);
                    rest = tail;
                }
                out.push_str(rest);
                Value::String(out)
            }
            Kind::Switch { on, cases, default } => cases.get(&plain(&self.path(t, slot, on))).map_or_else(|| default.clone(), |p| self.path(t, slot, p)),
            Kind::Sum { .. } | Kind::Count { .. } | Kind::Rollup { .. } => {
                let totals = self.totals(t, f);
                let x = totals.values[slot as usize];
                if totals.whole { Value::from(x as i64) } else { float((x * 10_000.0).round() / 10_000.0) }
            }
            Kind::Lookup { .. } => self.lookup(t, slot, f, r),
            Kind::TreePath { parent } => {
                let pf = self.spec.tables[t].field(parent).expect("checked");
                let pk = self.spec.tables[t].pk().expect("checked");
                let mut keys = vec![plain(&self.value(t, slot, pk))];
                let mut at = slot;
                // parents are always earlier slots, so this ends
                while let Some(up) = self.target(t, at, pf) {
                    keys.push(plain(&self.value(t, up, pk)));
                    at = up;
                }
                keys.reverse();
                Value::String(format!("/{}/", keys.join("/")))
            }
            Kind::Ref { table, dist, .. } => {
                // only reached for list items
                let p = self.spec.table(table).expect("checked");
                let s = self.pick_row(p, *dist, r);
                self.pk_of(kind, s)
            }
            Kind::Copy { from } => self.path(t, slot, from),
            Kind::Map { from, values, default } => map_value(&self.path(t, slot, from), values, default),
            Kind::Calc { op, args } => {
                let vals: Vec<Value> = args.iter().map(|a| match a {
                    Value::String(p) => self.path(t, slot, p),
                    v => v.clone(),
                }).collect();
                calc(op, &vals)
            }
            Kind::Share { of, min, max } => self.share(t, slot, f, of, *min, *max),
            Kind::List { of, min, max } => {
                let n = r.range(*min as i64, *max as i64);
                Value::Array((0..n).map(|_| self.make(t, slot, f, of, r)).collect())
            }
        }
    }

    /// The parent total is split with weights drawn per (parent, sibling), floored, so the
    /// siblings' sum is at most fraction * total <= total.
    fn share(&self, t: usize, slot: u64, f: usize, of: &str, min: f64, max: f64) -> Value {
        let total = self.path(t, slot, of);
        // siblings split a value only when it comes from their common parent
        let split = self.spec.tables[t].per.as_ref().is_some_and(|p| of.strip_prefix(p.ref_field.as_str()).is_some_and(|rest| rest.starts_with('.')));
        let (ps, k, n) = match self.parent_of(t, slot) {
            Some((_, ps, k)) if split => (ps, k, self.children(t, ps)),
            _ => (slot, 0, 1),
        };
        let mut fr = self.rng(t, ps, f, VALUE);
        let fraction = if min >= max { max } else { min + fr.f64() * (max - min) };
        // half the time a full range means the whole amount (full refund, not 99.9%)
        let fraction = if max >= 1.0 && fr.f64() < 0.5 { 1.0 } else { fraction };
        let weight = |i: u64| 0.2 + self.rng(t, ps.wrapping_mul(1009).wrapping_add(i), f, CHILDREN).f64();
        let part = weight(k) / (0..n.max(k + 1)).map(weight).sum::<f64>();
        match total.as_i64() {
            Some(v) => Value::from((v as f64 * fraction * part).floor() as i64),
            None => total.as_f64().map_or(Value::Null, |v| float((v * fraction * part * 100.0).floor() / 100.0)),
        }
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| as_time(v).map(|t| t as f64))
}

fn shift(base: &Value, secs: i64) -> Value {
    match base {
        Value::String(s) => parse_time(s).map_or(Value::Null, |t| iso(t + secs)),
        v => v.as_i64().map_or(Value::Null, |t| Value::from(t + secs)),
    }
}

/// Strings without quotes, everything else as JSON writes it.
fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

/// Looks up a value by its text form ("paid", "true", "3").
pub fn map_value(v: &Value, values: &std::collections::BTreeMap<String, Value>, default: &Value) -> Value {
    values.get(&plain(v)).unwrap_or(default).clone()
}

pub fn calc(op: &str, vals: &[Value]) -> Value {
    if vals.iter().any(|v| v.as_f64().is_none()) {
        return Value::Null;
    }
    if let Some(ints) = vals.iter().map(Value::as_i64).collect::<Option<Vec<_>>>() {
        let it = ints.into_iter();
        return Value::from(match op {
            "add" => it.fold(0i64, i64::saturating_add),
            "mul" => it.fold(1i64, i64::saturating_mul),
            "sub" => it.reduce(i64::saturating_sub).unwrap_or(0),
            "div" => it.reduce(|a, b| a.checked_div(b).unwrap_or(0)).unwrap_or(0),
            "min" => it.min().unwrap_or(0),
            _ => it.max().unwrap_or(0),
        });
    }
    let it = vals.iter().filter_map(Value::as_f64);
    let x = match op {
        "add" => it.sum(),
        "mul" => it.product(),
        "sub" => it.reduce(|a, b| a - b).unwrap_or(0.0),
        "div" => it.reduce(|a, b| if b == 0.0 { 0.0 } else { a / b }).unwrap_or(0.0),
        "min" => it.fold(f64::MAX, f64::min),
        _ => it.fold(f64::MIN, f64::max),
    };
    float((x * 1e6).round() / 1e6)
}

/// Uniform over [start,end), except spikes weigh `multiplier` times more.
fn spread(start: i64, end: i64, spikes: &[Spike], u: f64) -> i64 {
    let mut cuts: Vec<(i64, i64, f64)> = spikes
        .iter()
        .map(|s| (parse_time(&s.start).unwrap().max(start), parse_time(&s.end).unwrap().min(end), s.multiplier))
        .filter(|s| s.0 < s.1)
        .collect();
    if cuts.is_empty() {
        return start + (u * (end - start) as f64) as i64;
    }
    cuts.sort_by_key(|s| s.0);
    let mut segs = vec![];
    let mut at = start;
    for (a, b, m) in cuts {
        let a = a.max(at);
        if a > at {
            segs.push((at, a, 1.0));
        }
        if b > a {
            segs.push((a, b, m));
            at = b;
        }
    }
    if end > at {
        segs.push((at, end, 1.0));
    }
    let mut x = u * segs.iter().map(|s| (s.1 - s.0) as f64 * s.2).sum::<f64>();
    for (a, b, m) in &segs {
        let w = (b - a) as f64 * m;
        if x < w {
            return a + (x / m) as i64;
        }
        x -= w;
    }
    end - 1
}
