---
name: generate-data
description: Generate the dataset from a spawn-databuilder spec as JSONL, SQLite and/or a Postgres COPY script, at a chosen row count or size.
---

# generate-data

Run `serve-data` first. Needs a checked spec (`design-spec`).

```bash
curl -s -H 'content-type: application/json' http://127.0.0.1:7878/generate -d '{
  "spec_path": "C:/abs/spec.json",
  "out_dir": "C:/abs/out",
  "formats": ["jsonl", "sqlite", "postgres"],
  "target_mb": 1024
}'
```

- `formats`: any of `jsonl`, `sqlite`, `postgres`. Ask for only what is needed: SQLite is the slowest.
- Size: `target_mb` (approximate JSONL size) or `scale` (multiplies root rows). Omit both for the spec's rows.
- `data_only: true` leaves `CREATE TABLE` out of `data.sql`.
- `out_dir` must be new, empty or from an earlier run.
- Check free disk space before large runs: all three formats of 1 GB take about 2.5 GB.

Then run `validate-data` (needs `jsonl`). Report rows, files and seconds from the response.
