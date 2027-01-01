# Results (2027-01-01)

Machine: AMD Ryzen 7 5700 (16 threads), 16 GB, SSD 95% full, Windows 11, Docker 29.5.3, rustc 1.101.0.

## Engine speed, same task (customers, orders, refunds)

`bash bench/run.sh`, Linux containers, median of 3, process start included. Raw: `results/run.csv`.
mockdata commit eccb8cc, Faker 40.83.0. The Faker script is `faker_shop.py`, written for this test and single-threaded; Spawn uses all threads.

| rows | Spawn | mockdata | Faker script |
|---|---|---|---|
| 65 thousand | 0.06 s / 29 MB | 0.92 s / 133 MB | 0.85 s / 26 MB |
| 650 thousand | 0.31 s / 101 MB | 5.68 s / 479 MB | 5.90 s / 94 MB |

At 650 thousand rows, mockdata produced about half of the refunds above the order total: it has no rule for that. Spawn and the script: zero integrity violations. Spawn writes JSONL, mockdata CSV.

## 1 GB (8 tables, 5.4 million rows, `examples/stripe-billing.json`, `target_mb` 1024)

Native Windows, three runs each. Times vary a lot on this disk.

| output | runs (s) | median |
|---|---|---|
| JSONL (1.09 GB) | 11.2, 47.7, 43.0 | 43.0 |
| SQLite (722 MB) | 79.9, 150.5, 76.3 | 79.9 |
| Postgres COPY (556 MB) | 9.2, 94.6, 8.1 | 9.2 |

Target was under 2 minutes: met by the medians, missed by one SQLite run. Validation: 59 s, 2.3 GB peak, zero violations. Postgres 16 loaded the script in 39 s; independent SQL found no orphan and no over-refund.

## Agents: same request, one headless Claude (Sonnet 5.6) each

200 customers, 1000 orders, about 100 refunds. **One run each.** Prompts and runner: `agents/`.

| contestant | time | output tokens | cost (USD) | result |
|---|---|---|---|---|
| Claude writing a script | 28 s | 4,508 | 0.13 | passed |
| Claude with Faker | 31 s | 4,495 | 0.14 | passed |
| Claude with mockdata | 35 s | 4,834 | 0.22 | passed, but refunds capped at 500 cents (no rule for order total) |
| Claude with Spawn, first run | 38 s | 5,155 | 0.18 | refund ids had gaps (engine bug) |
| Claude with Spawn, after the fix | 29 s | 3,942 | 0.12 | passed |
| Claude writing rows itself | 204 s | 37,838 | 0.59 | passed the data checks; seed requirement not met (rows typed by hand) |

At this size Spawn has no clear advantage over a script Claude writes. Only Spawn was rerun after the fix. The checker first counted a date violation for mockdata that was its own timezone bug; scores above are after that correction.

## Not measured

syda (needs an LLM API key), SDV (needs real data to learn from), larger agent tasks, rule extraction from a real API description.
