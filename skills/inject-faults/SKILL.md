---
name: inject-faults
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Add controlled dirty data, business failures and traffic spikes to a spawn-databuilder spec to test how a system copes.
---

# inject-faults

Run `serve-data` first. Faults are off unless the user asks.

- Dirty data, in the spec root: `"faults": {"null_rate": 0.01, "duplicate_rate": 0.005, "disorder_rate": 0.02}`. Keys and refs are never touched. With duplicates, tables have no PRIMARY KEY.
- Business failures: raise the weights of failure states in `choice` fields (declined, past due) or the `p` of `per` tables (refunds).
- Peaks: `spikes` on `timestamp` fields.

Then run `generate-data` and `validate-data`. Every dirty cell is listed in `faults.jsonl`; give that file to the user as the expected answer.
