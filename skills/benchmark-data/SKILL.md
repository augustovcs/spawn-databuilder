---
name: benchmark-data
description: Benchmark the spawn-databuilder engine (speed, size, memory, integrity) and compare it with other generators on the same machine.
---

# benchmark-data

Run `serve-data` first.

For the user's own spec: call `generate-data` three times with the same `target_mb`, take the median `seconds` from the responses, then `validate-data` once at a smaller scale.

Comparison against other tools lives in the repository: `bench/README.md` has the commands. Publish a number only with the command, versions and machine next to it. Never report a tool you did not run.
