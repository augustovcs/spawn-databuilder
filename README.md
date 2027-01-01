<p align="center">
  <img src="docs/assets/spawn-cover.png" alt="Spawn" width="100%">
</p>

<p align="center">
  <img src="docs/assets/spawn-logo.png" alt="" width="88">
</p>

<h3 align="center">Synthetic data that adds up, built from your schema by Claude Code and a local Rust engine.</h3>

<p align="center">
  <img src="https://img.shields.io/badge/Claude%20Code-plugin-5a0a14?style=flat-square" alt="Claude Code plugin">
  <img src="https://img.shields.io/badge/engine-Rust-5a0a14?style=flat-square" alt="Rust engine">
  <img src="https://img.shields.io/badge/status-early-5a0a14?style=flat-square" alt="Early status">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-5a0a14?style=flat-square" alt="MIT license"></a>
</p>

<p align="center">
  <a href="#the-result">Result</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#what-the-engine-can-express">Rules</a> ·
  <a href="#the-panel">Panel</a> ·
  <a href="#limits">Limits</a>
</p>

Spawn is a Claude Code plugin for the day you need a lot of realistic data and the real data sits behind a closed or paid system. You hand it a schema (SQL, OpenAPI, documentation, a JSON sample or plain text). Claude writes a description of the data once. A Rust service on your machine then computes every row from that description.

Claude never writes rows, so volume does not cost tokens. The same description and seed give the same bytes again.

## The result

One run on the public [AdventureWorks schema for Postgres](https://github.com/lorint/AdventureWorks-for-Postgres): 68 tables, loaded into a database that already had all its constraints switched on.

| | |
|---|---|
| Rows | 7,710,804 in 68 tables, none empty |
| Size | 2.02 GB as JSONL, about 1 GB inside Postgres |
| Constraints | 90 foreign keys, 130 primary keys and 88 checks, all validated by the database |
| Lines per sales order | 5 to 140, depending on the kind of order |
| Orders whose subtotal differs from their lines | 0 |
| Who did the work | an isolated Claude (Sonnet 5.6) with only this plugin, from a request written like a first-time user |
| Cost of that run | US$ 8.62, about 40 minutes, 3 approval clicks |

Read these with the conditions. It is one run, on 2027-01-01. The engine gained lookups, sums and templates between the first plan and the second, and a run from a clean install has not been measured yet. The same run also left defects, listed under [limits](#limits).

![Overview of the run in the local panel](docs/assets/panel-overview.png)

Orders agree with their lines, and totals include tax and freight:

```
 orderid | orderdate  | online | lines | sum_of_lines | subtotal | total_due
---------+------------+--------+-------+--------------+----------+-----------
       1 | 2026-12-05 | t      |    10 |      8858.31 |  8858.31 |   9477.58
       2 | 2024-06-19 | t      |     5 |     13266.52 | 13266.52 |  15962.88
       3 | 2026-06-14 | t      |     5 |      4836.71 |  4836.71 |   5331.01
       4 | 2025-06-22 | t      |     6 |       401.34 |   401.34 |    496.23
```

Contact data is built from each person's name, on reserved domains and phone ranges:

```
 firstname | lastname |        emailaddress         | phonenumber
-----------+----------+-----------------------------+--------------
 Lydia     | Silva    | lydia.silva1@example.com    | +13965550158
 Darlene   | Prince   | darlene.prince2@example.com | +14135550182
 Alisha    | Hodges   | alisha.hodges3@example.com  | +16245550165
```

## Quick start

Inside Claude Code:

```
/plugin marketplace add augustovcs/spawn-databuilder
/plugin install spawn-databuilder@spawn-databuilder
```

Then ask in your own words:

```
Fill my test database with 2 GB of data. The schema is in ./schema.sql, and the database
is the Docker container my-pg, database app, user postgres.
```

Or call the entry skill directly:

```
/spawn-databuilder:spawn ./schema.sql size=2gb target=postgres
```

What happens next:

1. Your session starts a second, isolated Claude and relays what it does.
2. That Claude writes the description and reports the plan: tables, rows, size, and what it could not express.
3. A window opens on your desktop for each generation. Nothing is written until you click Yes.
4. The result opens in your browser.

### Requirements

- Claude Code.
- Rust, installed with [rustup](https://rustup.rs). The service compiles on first use, about a minute on an 8-core desktop plus the crate downloads.
- Python 3, to start the worker.
- On Windows, Git Bash.
- To load a database, `psql` or a Docker container that has it.

Developed and tested on Windows 11. The code for macOS and Linux exists, including the approval window (`osascript`, `zenity`), and has not been tried.

## How it works

```mermaid
flowchart LR
    U[You] -->|request| S[Your Claude session<br/>spawn skill]
    S -->|claude -p| W[Isolated worker<br/>build-dataset skill]
    W -->|spec.json| E[Rust service<br/>127.0.0.1]
    E -->|window: Yes or No| U
    E -->|JSONL, SQLite,<br/>Postgres COPY| F[(Files)]
    F --> D[(Your database)]
    E --> P[Web panel<br/>/graph /benchmark]
```

Two rules shape the design:

- The service never calls a model. Claude talks to it, and it only computes.
- Every value is a pure function of `(seed, table, row, field)`. Rows are generated in parallel, any parent value can be recomputed, and a run can be repeated exactly.

```mermaid
sequenceDiagram
    participant You
    participant Session as Your session
    participant Worker as Isolated worker
    participant Service as Rust service
    participant DB as Database

    You->>Session: "2 GB of data for this schema"
    Session->>Worker: request.md + /spawn-databuilder:build-dataset
    Worker->>Service: POST /plan (spec, size)
    Service-->>Worker: rows per table, size, confirm token
    Worker->>Service: POST /generate (confirm token)
    Service->>You: approval window
    You->>Service: Yes
    Service-->>Worker: files, receipt
    Worker->>DB: load in one transaction
    Worker->>DB: SQL that counts broken rules
    Worker-->>Session: report
    Session->>You: opens the panel
```

## What the engine can express

The worker can only use what the engine knows. An unknown field or rule is an error, and a rule it cannot express is reported to you instead of filled with noise.

| The value depends on | Rules | Examples |
|---|---|---|
| Nothing but itself | `serial`, `id`, `int`, `float`, `bool`, `choice`, `pattern`, `text`, `timestamp`, names | codes, dates with seasonal peaks |
| A category of the row | `by` on `int`, `float`, `text` and child counts | a range per sensor kind, names per country |
| A parent | `ref`, `copy`, `map`, `calc`, `share`, `only_when` | a refund smaller than its order |
| Rows that belong to it | `sum`, `count` | beds in a ward, lines of an invoice |
| Everything below it | `rollup` | folder sizes, the weight of a recipe |
| A row that applies to it | `lookup` | the rate valid on that date |
| Time and state | `after`, `sequence`, `per.when`, `keep_if` | discharge after admission |
| Other columns as text | `template` | e-mail from the name, an XML document |
| A place in a tree | `ref` with `earlier` or `above`, `tree_path` | org charts, bills of materials |
| Existing database keys | `hidden` fields | composite keys, with no extra columns |

A small piece of a description:

```json
{"name": "readings", "rows": 100000, "fields": [
  {"name": "id", "type": "serial"},
  {"name": "kind", "type": "choice", "values": ["temperature", "humidity"]},
  {"name": "value", "type": "float", "min": 0, "max": 100,
   "by": {"on": "kind", "cases": {"temperature": [-10, 45], "humidity": [20, 99]}}}
]}
```

The full language is in [docs/SPEC.md](docs/SPEC.md).

## The panel

The service serves its own pages on a high local port (47613, or the next free one). The templates are compiled into the binary, so no model writes HTML. Each request gets a page with the input you gave, the spec, charts, the table map, sample rows, check results and downloads.

![Map of the 68 tables](docs/assets/panel-relations.png)

![Sample rows of one table](docs/assets/panel-tables.png)

## Approval and safety

- `/generate` needs the token from `/plan`, and then the service opens a desktop window showing rows, size and folder. The button that has focus is No.
- No environment variable turns the window off. Only a separate build with the `unattended` feature does, for CI and benchmarks, and a plugin hook asks you before Claude compiles it.
- The service listens on `127.0.0.1` only, and refuses other hosts and browser origins.
- The service writes only into folders that are new, empty or its own.

Know this before you run it:

- The isolated worker runs without permission prompts for `bash`, `python`, `docker exec` and `psql`, because nobody is there to answer them. Treat a run like any script you execute on your machine.
- An agent with a shell runs as your user. It cannot click the window by accident, but editing the source or automating the mouse would get around it.
- Never point it at a production database.

## Skills

| Skill | Role |
|---|---|
| `spawn` | Entry point. Starts the isolated worker, relays it, opens the result |
| `build-dataset` | The worker's pipeline |
| `serve-data` | Builds and starts the service |
| `import-source` | Turns the input into entities and a list of rules |
| `design-spec` | Writes and checks the description |
| `generate-data` | Plans, generates, opens the page |
| `validate-data` | Checks the files and fixes the description |
| `seed-database` | Loads SQLite or Postgres and proves the rules with SQL |
| `inject-faults` | Adds dirty values, business failures and peaks, with a log of each |
| `extend-engine` | Adds a missing rule type to the engine |
| `benchmark-data` | Runs benchmarks and shows them in the panel |

`extend-engine`, `inject-faults` and `benchmark-data` have not been exercised as skills yet.

## When not to use it

For a few thousand simple rows, ask Claude to write a script. In our own comparison (200 customers, 1,000 orders, one run each) Spawn took 29 s and US$ 0.12, and a script written by Claude took 28 s and US$ 0.13.

Spawn starts to pay off when the volume is large, the run has to be repeatable, or many tables have to agree with each other.

Engine speed on the three-table task, measured before the cross-table rules were added ([method and raw numbers](bench/RESULTS.md)):

| Rows | Spawn | mockdata | Faker script (one thread) |
|---|---|---|---|
| 65 thousand | 0.06 s, 29 MB | 0.92 s, 133 MB | 0.85 s, 26 MB |
| 650 thousand | 0.31 s, 101 MB | 5.68 s, 479 MB | 5.90 s, 94 MB |

## Limits

- The quality of the data depends on the description Claude writes. Review the plan, and the rules it marks as inferred.
- `/validate` does not recompute sums, lookups, templates or rollups. The panel says how many fields were not rechecked.
- Loading into Postgres goes through a script file. Direct loading exists only for SQLite.
- No CSV or Excel output.
- In the AdventureWorks run, one view that parses XML returned no rows, person names did not follow the country of the address, and inventory quantities were random.
- Not yet verified: a run from a clean install without help, other large schemas since the latest rules, macOS and Linux, and prebuilt release binaries.

## Development

```bash
git clone https://github.com/augustovcs/spawn-databuilder
cd spawn-databuilder
cargo test --release          # engine, validator, size planning
bash tests/guard_hook.sh      # the permission hook
claude --plugin-dir .         # try the plugin from the working copy
```

| Path | Content |
|---|---|
| `src/` | service, engine, validator, panel |
| `skills/`, `hooks/`, `scripts/` | the plugin |
| `eval/` | 10 inputs with answer keys, for rule extraction by model |
| `bench/` | speed and agent comparisons |
| `examples/` | two small specs |
| `docs/` | spec language and [decision records](docs/decisions/README.md) (in Portuguese) |

Data and builds live in `~/.spawn`. `SPAWN_HOME` moves it, and `SPAWN_PORT` fixes the port.

## Credits

Name lists come from [Faker](https://github.com/joke2k/faker) (MIT). The example schema is [AdventureWorks for Postgres](https://github.com/lorint/AdventureWorks-for-Postgres) (MIT), a port of Microsoft's sample database.

## License

[MIT](LICENSE)
