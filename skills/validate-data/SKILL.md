---
name: validate-data
description: Check generated data against the spec rules (keys, references, state and sum rules, JSON Schema) and report violations.
---

# validate-data

Run `serve-data` first. Needs JSONL output.

```bash
curl -s -H 'content-type: application/json' http://127.0.0.1:7878/validate -d '{"spec_path":"C:/abs/spec.json","out_dir":"C:/abs/out"}'
```

`ok: true` means zero unexplained violations. `explained_by_injected_faults` counts problems you asked for.

Memory grows with volume (roughly 2.3 GB for 1 GB of data). For big sets, validate a smaller `scale` of the same spec and seed.

A violation with no injected fault is a wrong spec or an engine bug: show the `examples`, fix the spec, and if the spec is right, report the bug. Never edit the generated files to make it pass.

Validation proves the data follows the spec. It does not prove the spec matches the real platform: review rules marked as inferred.
