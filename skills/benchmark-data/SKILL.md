---
name: benchmark-data
description: Run a Spawn benchmark and show it at /benchmark. type=rules (does Claude extract and enforce the input's rules), type=agents (plugin against Claude writing a script), type=engine (speed by volume). mode=single or mode=multi (Haiku, Sonnet and Opus).
argument-hint: "type=rules|agents|engine [mode=single|multi] [model=haiku|sonnet|opus] [cases=id,id] [spec=path]"
---

# benchmark-data

Run `serve-data` first. Needs Python 3.

Read `type`, `mode`, `model` and `cases` from the arguments. Defaults: `type=rules mode=single model=sonnet`.

`type=engine` takes `spec=path` (`--spec`) to measure that spec at 256 MB, 1 GB and full size, with validation, formats and memory.

`rules` and `agents` start one headless Claude per case, model and contestant and spend real tokens. Say how many runs that is (10 cases; multi triples it, agents doubles it) and go on: the runner's window is the confirmation.

The runner opens one window asking the user to approve the whole benchmark, then builds a separate service without the per-generation window and removes it at the end. Tell the user a window is coming.

```bash
python "${CLAUDE_SKILL_DIR}/../../eval/run.py" --type rules --mode multi
```

Add `--model` (single mode) or `--cases a,b` when given. The cases and their answer keys are in `eval/cases.json`. Then open the page:

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/open-ui.sh" /benchmark
```

Report the numbers with their conditions: runs per combination, date, who wrote the answer key. Never report a tool or model you did not run. Speed comparison against other generators: `bench/run.sh`.
