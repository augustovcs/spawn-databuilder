---
name: seed-database
description: Load generated data into a development or test database (SQLite or Postgres).
---

# seed-database

Run `serve-data` first. Confirm with the user which database, and that it is not production. Never load into production.

SQLite, appending into existing tables (columns matched by name):
```bash
curl -s -H 'content-type: application/json' http://127.0.0.1:7878/load -d '{"spec_path":"C:/abs/spec.json","out_dir":"C:/abs/out","sqlite_path":"C:/abs/app.db"}'
```

Postgres: `data.sql` from `generate-data` (format `postgres`):
```bash
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 --single-transaction -f C:/abs/out/data.sql
```
For tables that already exist, generate with `"data_only": true`. No `psql` locally: `docker cp` the file into the database container and run `psql -f` there. Do not print connection strings or passwords.
