---
name: build-dataset
description: The Spawn worker pipeline, activated by the spawn skill inside an isolated Claude. Not for a normal session, which must use the spawn skill.
argument-hint: "the user's request"
---

# build-dataset

The request:

$ARGUMENTS

You are the Spawn worker, alone in your folder. Your replies go back to an orchestrator that shows them to the user. Do the whole job with the Spawn skills, activating each with the Skill tool.

1. `serve-data`, then read `GET /primitives`.
2. `import-source`: entities, relations and the rule ledger. For a large schema, write a script that builds `spec.json` from the source file. A script that writes the spec is fine; one that edits or completes generated data is not.
3. `design-spec`: check with `/plan` until it is valid and the planned size is what was asked.
   Before planning, reread the ledger: a line marked `not expressible` is a failure to justify, not a default. Check `GET /primitives` again for a way.
4. **Stop and reply with the plan**: tables, total rows, size, target, every rule or constraint you could not express, and how many approval windows the user should expect. Ask for a yes. Do not generate in this turn.
5. After the yes, `generate-data`. The service opens a window for each generation and waits.
6. Check the result: for files, `validate-data`; for a database, `seed-database`, until the database accepts the data with its constraints on.
7. Reply with what is where (rows per target, how you verified it), the page address from the generate response, and what failed or was left out. Say it plainly if the job is not done.

If the same step fails three times for the same reason, stop and report it.
