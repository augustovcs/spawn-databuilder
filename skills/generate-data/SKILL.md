---
name: generate-data
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Generate the dataset from a spawn-databuilder spec as JSONL, SQLite and/or a Postgres COPY script, at a chosen size (rows or GB), after the user confirms it. Opens the result in the web panel.
argument-hint: "[rows=N | mb=N | gb=N] [formats=jsonl,sqlite,postgres]"
---

# generate-data

Run `serve-data` first. Needs a checked spec (`design-spec`).

The output is what the engine writes. Never write a script that edits, derives or completes the generated files, and never add helper columns to fake a rule. A rule the spec language cannot express stays unmet: say which one, before asking for confirmation, and offer `extend-engine`.

## 1. Size

Take it from the arguments or the request: `rows=N` → `"target_rows": N` (all tables together), `mb=N` → `"target_mb"`, `gb=N` → `"target_gb"` (both are JSONL size). At most one. None given: ask which size, or propose the spec's own rows.

## 2. Plan

```bash
curl -s -H 'content-type: application/json' $SPAWN/plan -d '{"spec_path":"C:/abs/spec.json","target_rows":100000}'
```

Plan with the same size parameter you will send to `/generate`.

## 3. Confirm (mandatory, every time)

Show the user: each table with its rows, total rows, size, formats, output folder, and every rule you inferred or could not express. Then ask for a yes, with AskUserQuestion when available, otherwise by ending your turn with the question.

- A size named in the original request is not a confirmation: the user has not seen the plan yet.
- Do not send `confirm` until a user message that came after the plan says yes. No exception for small sizes, tests or time pressure.
- Changing the size, tables or fields gives a new token: show the new plan and ask again.

## 4. Generate

A plugin hook makes Claude Code ask the user to approve the `/generate` command; in permission modes that do not ask a person it is blocked. Call the service exactly as below, one `curl` with the URL written out. Never reach `/generate` through a script, a variable that hides the path or any other route. If it is denied, stop and tell the user.

```bash
curl -s -H 'content-type: application/json' $SPAWN/generate -d '{
  "spec_path": "C:/abs/spec.json",
  "out_dir": "C:/abs/out",
  "formats": ["jsonl"],
  "target_rows": 100000,
  "confirm": "<confirm from the plan>",
  "title": "short name of this request, in English",
  "source": {"kind": "openapi", "path": "C:/abs/spawn/source.json"}
}'
```

- `source.kind`: openapi, swagger, asyncapi, graphql, prisma, sql, jsonschema, json, docs or chat.
- `formats`: ask only for what is needed, SQLite is the slowest. `jsonl` is required for validation.
- `data_only: true` leaves `CREATE TABLE` out of `data.sql`.
- `out_dir` must be new, empty or from an earlier run.
- Check free disk space before large runs: all three formats of 1 GB take about 2.5 GB.

The service then opens a window on the user's desktop asking to generate, and waits for the answer. Say so before the call, and run it with `curl --max-time 600` and a Bash timeout of 600000. A 403 means the user said no: stop. If the call times out, do not send it again; the window is still open, so check `receipt.json` in `out_dir` after the user answers.

## 5. Check, fix, show

Run `validate-data`. Then open the page the response returned:

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/open-ui.sh" "/graph?run=<id from page>"
```

Report rows, files, seconds, validation result, rules not covered and the page URL.
