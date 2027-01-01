---
name: design-spec
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Write and check a spawn-databuilder spec (JSON) from imported entities and rules, for any domain.
---

# design-spec

Run `serve-data` first and read `GET /primitives`. The spec may only use what is listed there.

The domain can be anything: health, logistics, education, IoT, finance, government, games, a file system, a business. Learn the domain from the source; do not assume it looks like a shop.

## The bar

Data that would pass for production, not filler that satisfies constraints. For **every column** ask: *would a person expect this value to follow from something else?* If yes, derive it. A random value is only right when nothing decides it.

| the value depends on | use |
|---|---|
| rows that belong to this one | `sum`, `count` |
| everything below it in a hierarchy or composition graph | `rollup` |
| a parent, directly | `copy`, `calc`, `share`, `map` |
| the row of another table that applies to it (by key, by date) | `lookup`, with `latest` for validity periods |
| a category of the row or its parent | `by` on `int`, `float`, `text` and `per`; `switch` |
| a state or lifecycle | `only_when`, `per.when`, `after`, `keep_if` |
| other columns as text | `template` (codes, identifiers, addresses, links, XML or JSON shaped like the declared schema) |
| its position in a tree | `ref` with `earlier` or `above`, `tree_path` |
| history of events that happened elsewhere | `per` child of the real source plus `copy`; `switch` over hidden refs for mixed sources |

- **Vocabulary belongs to the domain and to the row.** Write `banks` with hundreds of distinct entries (a script may generate them, Faker included), keyed per category with `by` (`"species:mammal"`, `"first:BR"`), so a name matches its country and a description matches its type.
- **Ranges belong to the category.** A sensor, job, exam or product type has its own range: `by`.
- **Spread** like reality: skewed child counts (`per.dist`, `per.by`) with no small flat cap, popular parents (`zipf`), peaks (`spikes`), weighted states.
- **Real public reference data** (countries, currencies, units, standard codes, rates): use it; you may fetch a public source with `curl`, and say which.

## Steps

1. Write `<project>/spawn/spec.json`. Table and field names exactly as in the source.
2. Check it, and fix every error before going on:
   ```bash
   curl -s -H 'content-type: application/json' -d '{"spec_path":"C:/abs/spec.json"}' $SPAWN/plan
   ```
3. Loading into an existing database: its constraints are part of the ledger and its schema does not change.
   - Composite primary key: a `hidden` serial is the engine's key. Make the combination unique by construction (one child per parent, or a `sequence` per parent, drawn on the parent, never per child), never by luck.
   - Composite foreign key: a `hidden` `ref` to the parent row, then `copy` each column from it.
   - Tables are written in the order of their references and lookups. If you replace a reference with plain numbers, keep a `hidden` `ref` so that table is written first.
   - Read what the database computes from the data (views, materialized views, generated columns, triggers). The data must make them work, including the exact shape of XML or JSON they parse.
4. Walk the rule ledger line by line against the spec. Each line is expressed or reported as not expressible, with the reason. Before writing "not expressible", look again for a way with a hidden field, a hidden ref or a combination: a total over a filtered set, for example, is `sum` with `where` over a hidden copy of the state.

Do not plan a post-processing script for what the spec cannot express: generate what it can and report the rest.

Then continue with `generate-data`. If a rule cannot be expressed, offer `extend-engine`.
