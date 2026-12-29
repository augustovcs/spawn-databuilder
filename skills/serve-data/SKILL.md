---
name: serve-data
description: Build (first time) and start the local Spawn service. Run this before any other spawn-databuilder skill; all generation goes through the service.
---

# serve-data

```bash
bash "${CLAUDE_SKILL_DIR}/../../scripts/ensure-service.sh"
```

It prints the service URL. The first run compiles the service with cargo (a few minutes and crate downloads); later runs only start it. If Rust is missing, ask the user before installing anything.

Then read the spec language once: `curl -s http://127.0.0.1:7878/primitives`.

Paths sent to the service must be absolute. In Git Bash use `C:/...` form (`pwd -W`), not `/c/...`.
