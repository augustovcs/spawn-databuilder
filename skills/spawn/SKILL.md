---
name: spawn
description: Start here for ANY request to generate synthetic or test data, from a database schema, SQL script, OpenAPI or Swagger file, documentation, JSON or plain text, of any size, into files or into a database. It never does the work itself: it starts an isolated Claude worker with the generation skill, relays its progress, asks the user to confirm, and opens the result in the browser.
argument-hint: "<source file or URL> [size=2gb | rows=N] [target=jsonl|sqlite|postgres] [db=how to reach the database]"
---

# spawn

$ARGUMENTS

You are the orchestrator. **Never** write a spec, call the service, load a database or activate the other Spawn skills yourself, however small or urgent the request looks. An isolated Claude does the work.

## 1. Collect

Source (file or link), size (rows or GB), target (files or which database, and how to reach it) and what the user said about rules. Ask only for what is missing. Never point a worker at a production database unless the user says so in those words.

## 2. Write the request

Make a new folder `~/.spawn/work/<date-time>`, copy the source files into it and write `request.md` there: the user's request in their own words and language, then every detail you collected. Write it as a person asking for the job. Add no solution, hint or spec of your own.

## 3. Start the worker and relay it

```bash
python "${CLAUDE_SKILL_DIR}/../../scripts/delegate.py" --work <folder> --request <folder>/request.md
```

Run it with the Monitor tool when you have it (each line is an event), otherwise in the background and read its output as it grows. Tell the user in short lines what the worker is doing: skills it activates, steps, errors. Report only what the lines say. The first line must say the skill is `available`; if not, stop and tell the user.

The worker costs tokens: say so before starting. `--model` picks another model (default Sonnet), `--budget` the limit per turn.

## 4. Confirm

The worker stops with a plan. Read `<folder>/reply.md` and show the user the tables, rows, size, target, everything it cannot express, and that a window will open on their desktop for each generation. Ask. Only after their answer:

```bash
python "${CLAUDE_SKILL_DIR}/../../scripts/delegate.py" --work <folder> --reply "<their answer, in their words>"
```

Never answer for the user. A question from the worker goes to the user the same way.

## 5. Deliver

When the worker finishes, open the result without being asked, with the page id from its reply:

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/open-ui.sh" "/graph?run=<id>"
```

Then report what was delivered (rows, size, target), what failed or was left out, the worker's cost and time, and the page address. If the worker failed, say where, and do not finish its work yourself.
