---
name: serve-data
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Build (first time) and start the local Spawn service and its web panel. Run this before any other spawn-databuilder skill; all generation goes through the service.
---

# serve-data

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/ensure-service.sh"
```

It prints the service URL, for example `http://127.0.0.1:47613`. The port is high and can change: use the printed URL wherever another skill writes `$SPAWN` (shell variables do not survive between commands, so write it out). The first run compiles the service with cargo (a few minutes and crate downloads); later runs only start it. If Rust is missing, ask the user before installing anything.

Then read the spec language once: `curl -s $SPAWN/primitives`.

Paths sent to the service must be absolute. In Git Bash use `C:/...` form (`pwd -W`), not `/c/...`.

The panel is at `$SPAWN/graph` (data, one page per request) and `$SPAWN/benchmark`. Open it with:

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/open-ui.sh" /graph
```

The pages are fixed templates inside the service. Never write HTML for them yourself.
