---
name: seed-database
description: Step of a Spawn worker run (a normal session starts with the spawn skill). Load generated data into a development or test database (SQLite or Postgres).
---

# seed-database

Run `serve-data` first. Confirm with the user which database, and that it is not production. Never load into production.

SQLite, appending into existing tables (columns matched by name):
```bash
curl -s -H 'content-type: application/json' $SPAWN/load -d '{"spec_path":"C:/abs/spec.json","out_dir":"C:/abs/out","sqlite_path":"C:/abs/app.db"}'
```

Postgres: `data.sql` from `generate-data` (format `postgres`, `"data_only": true` when the tables exist). Load it in one transaction, so a rejected row leaves the database as it was. Tables in schemas other than `public` need the search path:
```bash
docker exec -i <container> psql -U <user> -d <db> -q -v ON_ERROR_STOP=1 --single-transaction -c "SET search_path = <schemas>, public" -f - < C:/abs/out/data.sql
```
For a large volume, load a small sample first (`target_mb` of a few dozen), fix what the database rejects, empty the tables you filled, then generate the full size. Each generation opens an approval window: say how many to expect. Afterwards count the rows per table in the database.

After loading, prove with SQL what `/validate` lists in `unchecked`, one query per rule that counts the rows breaking it (totals against their parts, counters, looked-up values, vocabularies and ranges that follow a category, history against its source, hierarchies without cycles), and report each count.

Then check what the database itself derives: every view and materialized view that had sources must return rows (refresh materialized ones), and generated columns must not be empty. An empty view is a failure to fix or to report by name. Finally read a few rows of several related tables side by side and look for contradictions a person would notice.

Without Docker:
```bash
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 --single-transaction -f C:/abs/out/data.sql
```
For tables that already exist, generate with `"data_only": true`. No `psql` locally: `docker cp` the file into the database container and run `psql -f` there. Do not print connection strings or passwords.
