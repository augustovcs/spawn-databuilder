---
name: extend-engine
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Add a missing primitive to the spawn-databuilder Rust engine, with a test, when a rule cannot be expressed in the spec.
---

# extend-engine

Use only when the spec language cannot express a rule. First try composing `calc`, `map`, `copy`, `share`, `only_when`, `keep_if`.

The source is at `${CLAUDE_SKILL_DIR}/../..`. If that is an installed plugin cache, tell the user the change is lost on plugin update and prefer a clone of the repository.

Touch, in order:
1. `src/spec.rs`: the `Kind` variant, its checks, and its dependencies (`deps`)
2. `src/engine.rs`: `make`. The value must be a pure function of (seed, table, slot, field): use the `Rng` passed in, no global state, no clock
3. `src/out.rs`: `column_type`
4. `src/check.rs`: verify the rule independently of the engine
5. `docs/SPEC.md`: one table row
6. `tests/engine.rs`: one test that fails without the change

Run `cargo test --release`, show the user the diff, and only then run `serve-data` (it rebuilds).

Never add a primitive that runs commands, reads files or calls the network.
