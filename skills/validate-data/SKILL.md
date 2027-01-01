---
name: validate-data
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Check generated data against the spec rules and the rule ledger (keys, references, state and sum rules, JSON Schema), fix the spec and regenerate until it passes.
---

# validate-data

Run `serve-data` first. Needs JSONL output.

```bash
curl -s -H 'content-type: application/json' $SPAWN/validate -d '{"spec_path":"C:/abs/spec.json","out_dir":"C:/abs/out"}'
```

`ok: true` means zero unexplained violations. `explained_by_injected_faults` counts problems you asked for.

## Correction loop (every input format)

1. The validator only knows the spec. Also read a few rows per table and check them against the rule ledger from `import-source`: a rule missing from the spec passes validation and is still wrong.
2. On a violation or a missed rule, fix the spec, never the generated files, and generate again. Same tables, fields and size keep the same `confirm` token.
3. At most three rounds. Then report what still fails, with the `examples`. If the spec is right and the data is wrong, it is an engine bug: say so.

Memory grows with volume (roughly 2.3 GB for 1 GB of data). For big sets, validate a smaller size of the same spec and seed.

Validation proves the data follows the spec. It does not prove the spec matches the real platform: review rules marked as inferred.
