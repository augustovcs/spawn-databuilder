---
name: design-spec
description: Write and check a spawn-databuilder spec (JSON) from imported entities and rules, and confirm volumes and assumptions with the user.
---

# design-spec

Run `serve-data` first and read `GET /primitives`. The spec may only use what is listed there.

1. Write `<project>/spawn/spec.json`. Order tables parents first.
2. Make data realistic, not just valid: `zipf` for popular parents, `lognormal` for money, weights for states, `spikes` for seasonal peaks, small text `banks` you write yourself (20 to 200 sentences).
3. Express rules structurally: `copy`, `map`, `calc`, `share`, `only_when`, `per.when`, `keep_if`. Add a JSON Schema in `table.schema` when an OpenAPI component exists.
4. Check it:
   ```bash
   curl -s -H 'content-type: application/json' -d '{"spec_path":"C:/abs/spec.json"}' http://127.0.0.1:7878/spec/check
   ```
5. Tell the user rows per table, estimated size, and every inferred rule. Ask only what changes the data.

If a rule cannot be expressed, say so and offer `extend-engine`. Do not fake it with random values.
