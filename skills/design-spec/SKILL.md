---
name: design-spec
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Write and check a spawn-databuilder spec (JSON) from imported entities and rules, and confirm volumes and assumptions with the user.
---

# design-spec

Run `serve-data` first and read `GET /primitives`. The spec may only use what is listed there.

1. Write `<project>/spawn/spec.json`. Order tables parents first. Table and field names: exactly the ones the user asked for.
2. Make data realistic, not just valid: `zipf` for popular parents, `lognormal` for money, weights for states, `spikes` for seasonal peaks, small text `banks` you write yourself (20 to 200 sentences).
3. Express rules structurally: `copy`, `map`, `calc`, `share`, `only_when`, `per.when`, `keep_if`. Add a JSON Schema in `table.schema` when an OpenAPI component exists.
4. Check it, and fix every error it reports before going on:
   ```bash
   curl -s -H 'content-type: application/json' -d '{"spec_path":"C:/abs/spec.json"}' $SPAWN/plan
   ```
5. The target is an existing database: its constraints are part of the ledger, and the output must load without changing its schema.
   - Composite primary key: a `hidden` serial field is the engine's key. Make the combination unique structurally (one child per parent, or a `sequence` per parent), never by luck.
   - Composite foreign key: a `hidden` `ref` to the parent row, then `copy` each column from it.
   - Tables are written in the order of their references. If you replace a reference with plain numbers, keep a `hidden` `ref` to that table or it may load too late.
6. Walk the rule ledger from `import-source` line by line against the spec. Each line is either expressed or reported to the user as not expressible.

Do not plan a post-processing script for what the spec cannot express: generate what it can and report the rest.

Then continue with `generate-data`, which asks the user to confirm the size. If a rule cannot be expressed, offer `extend-engine`.
