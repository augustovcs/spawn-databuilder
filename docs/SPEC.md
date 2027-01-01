# Spawn spec (version 1)

A spec is one JSON object. The engine only does what is listed here. Anything else is an error.

## Root

- `version`: 1
- `seed`: integer. Same spec + same seed = same bytes (JSONL and Postgres).
- `locale`: `en_US` (default) or `pt_BR` (names, phones)
- `banks`: `{"bank_name": ["sentence", ...]}`, used by `text`
- `tables`: list of tables
- `faults` (optional, off by default): `null_rate`, `duplicate_rate`, `disorder_rate` (0..1)

## Table

- `name`: letters, digits, `_`
- exactly one of:
  - `rows`: number of rows
  - `per`: children of another table: `{"ref": "<ref field>", "min": 0, "max": 3, "p": 0.2, "when": {"field": "status", "in": ["succeeded"]}}`. `p` (>= 0.05) is the chance a parent has children; `when` reads the parent row.
- `keep_if` (optional): drop rows that fail `{"left": path, "op": "lt|le|gt|ge", "right": path}`. A null side keeps the row.
- `fields`: ordered list. One must be `id` or `serial` (the primary key).
- `schema` (optional): JSON Schema of one JSONL row, checked by validate
- `source` (optional): where each rule came from (doc quote, schema path)

`per` also takes `dist` (`uniform`, `lognormal` = mostly few and sometimes many, `zipf`, `normal`) and `by`: `{"field": "onlineorderflag", "cases": {"true": [1, 5], "false": [5, 60]}}`, another [min, max] chosen by a parent value. `max` up to 1000.

## Field

`{"name": "...", "type": "...", ...}` plus optionally:

- `null_rate`: 0..1, nulls that belong to the domain
- `hidden`: `true` for a field the engine needs (a key, a reference to `copy` from) and that is not written to any output. Use it for tables whose key is composite in the source schema (hidden `serial`), and for composite foreign keys (hidden `ref`, then `copy` each column from it)
- `only_when`: `{"field": "status", "in": ["canceled"]}`, otherwise null

A name with a dot (`address.city`) becomes a nested object in JSONL.

A **path** is a field of the row (`amount`) or follows refs (`price.unit_amount`, `subscription.price.unit_amount`).

## Types

| type | params | notes |
|---|---|---|
| `id` | `prefix` | unique string key |
| `serial` | | 1, 2, 3 |
| `const` | `value` | any JSON |
| `int` | `min`, `max`, `dist` | `dist`: uniform, normal, zipf, lognormal (min > 0). Money in cents |
| `float` | `min`, `max`, `decimals`, `dist` | |
| `bool` | `p` | chance of true |
| `choice` | `values`, `weights` | states, enums |
| `first_name`, `full_name`, `company` | | |
| `email` | | unique, always `@example.com` |
| `phone` | | numbers reserved or invalid on purpose |
| `pattern` | `pattern` | `#` digit, `?` letter, `*` either |
| `text` | `bank`, `min`, `max` | joins `min..max` sentences from the bank |
| `timestamp` | `start`, `end`, `iso`, `spikes` | unix seconds unless `iso: true`. `spikes`: `[{"start","end","multiplier"}]` |
| `after` | `from`, `min_secs`, `max_secs` | time after another time field |
| `sequence` | `from`, `step_secs` | k-th child: `from + k * step` (per tables only) |
| `ref` | `table`, `dist` | foreign key; `zipf` = few parents get most rows |
| `copy` | `from` | same value as a path |
| `map` | `from`, `values`, `default` | translates a value, e.g. invoice status to payment status |
| `calc` | `op`, `args` | add, sub, mul, min, max over numbers and paths |
| `share` | `of`, `min`, `max` | fraction of a parent value; siblings never sum above it |
| `list` | `of`, `min`, `max` | array; `of` is a type object such as `{"type": "ref", "table": "tags"}` |
| `last_name` | | a surname from the built-in list |
| `int`, `float` + `by` | `by: {"on": path, "cases": {value: [min, max]}}` | the range follows a category: a sensor kind, a job, an exam |
| `text` + `by` | `by: path` | uses the bank `"<bank>:<value>"` (`"first:BR"`, `"unit:humidity"`), else `<bank>` |

## Rules across rows and tables

| type | fields | what it does |
|---|---|---|
| `sum` | `table`, `by`, `field`, `where` | adds `field` over the rows of `table` whose ref `by` points at this row (a ward's beds, a sensor's readings, an order's lines) |
| `count` | `table`, `by`, `where` | how many such rows |
| `lookup` | `table`, `match`, `latest`, `take` | `take` of a row of `table` where its fields equal values of this row: `{"match": {"tocurrencycode": "currency"}, "latest": {"by": "ratedate", "until": "orderdate"}, "take": "id"}`. Without `latest`, a random matching row |
| `switch` | `on`, `cases`, `default` | a different path per value of `on`. With three hidden refs it mirrors several source tables into one history table |
| `template` | `format` | text from values: `"SO{salesorderid:08}"`, `"{firstname|slug}.{lastname|slug}@example.com"`, XML or JSON documents, links. Modifiers `lower`, `upper`, `slug`, `xml`, pad width. No literal braces |
| `ref` + `above` | `above` | the row picked comes after the one another ref field picked: bill of materials with no cycles and no self pairs |
| `ref` + `earlier` | `earlier: true` | ref to the same table, an earlier row or null: hierarchies |
| `rollup` | `field`, and `parent` or `edges` | this row's `field` plus everything under it: `parent` = an `earlier` self ref (folder sizes, headcount); `edges` = `{"table", "from", "to", "times"}` where `to` is `above` `from` (recipes, assemblies, credits of prerequisites) |
| `tree_path` | `parent` | `/1/5/9/` from the root to this row, following an `earlier` ref |

A history table that mirrors one source is a `per` child of it (`min` 1, `max` 1) with `copy` fields. `calc` also has `div`. `/validate` does not recompute `sum`, `count`, `rollup`, `lookup`, `switch`, `template` or `tree_path`, and accepts any declared range for `by` (it lists them in `unchecked`): check them in the target database.

No cycles: a value cannot depend on itself through any chain of refs or paths.

## Service

`http://127.0.0.1:<port>`: 47613 or the next free port, written to `~/.spawn/port` (`SPAWN_PORT` forces one). All POST bodies are JSON.

- `GET /health`, `GET /primitives` (this document)
- `POST /plan` (or `/spec/check`) `{"spec" | "spec_path", size}` → errors, or rows and MB per table plus a `confirm` token
- `POST /generate` `{"spec" | "spec_path", "out_dir", "formats": ["jsonl","sqlite","postgres"], size, "confirm", "title", "source": {"kind", "path" | "text"}}`. Without the right `confirm` it answers 409 with the plan and writes nothing. With it, the service opens a window on the desktop and writes only after the person clicks Yes (403 on No). `out_dir`: absolute, new, empty or from a previous run
- size: at most one of `target_rows` (all tables together), `target_mb`, `target_gb` (JSONL size), `scale`
- `POST /validate` `{"spec", "out_dir"}` → violations by rule (needs jsonl)
- `POST /load` `{"spec", "out_dir", "sqlite_path"}` → append into an existing SQLite database
- `POST /shutdown` `{}`
- Web panel (GET, HTML): `/graph` (one page per request) and `/benchmark`
- `GET /download?run=<id>&file=<name | spec.json | all.zip>`: files that request wrote
