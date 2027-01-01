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
4. Write the plan in a short message (tables, total rows, size, target, every rule you could not express, how many windows to expect) and **go on without waiting**. Stop for an answer only when something essential is missing, never to ask permission to generate.
5. `generate-data`. The service opens a window for each generation and waits: that is the user's confirmation.
6. Check the result, sample first, then the full size. **Always run `validate-data`**, whatever the target, so the panel shows the outcome (generate `jsonl` along with any database format). For a database, also `seed-database`, until it accepts the data with its constraints on, and prove by SQL the fields the validator lists in `unchecked`.
7. Reply with what is where (rows per target, how you verified it), the page address from the generate response, and what failed or was left out. Say it plainly if the job is not done.

If the same step fails three times for the same reason, stop and report it.
