"""Same independent integrity check for every tool (CSV or JSONL output)."""
import csv, json, os, sys
from datetime import datetime, timezone

def rows(d, name):
    p = f"{d}/{name}.jsonl"
    if os.path.exists(p):
        with open(p, encoding="utf-8") as f:
            yield from map(json.loads, f)
    else:
        with open(f"{d}/{name}.csv", encoding="utf-8", newline="") as f:
            yield from csv.DictReader(f)

def t(s):
    d = datetime.fromisoformat(s.replace("Z", "+00:00"))
    return (d if d.tzinfo else d.replace(tzinfo=timezone.utc)).timestamp()  # no zone means UTC
d = sys.argv[1]
signup = {int(r["id"]): t(r["signup_date"]) for r in rows(d, "customers")}
orders, bad = {}, {"orphans": 0, "time_order": 0, "refund_over_order": 0}
for r in rows(d, "orders"):
    c = int(r["customer_id"])
    orders[int(r["id"])] = (int(r["total_cents"]), t(r["placed_at"]))
    if c not in signup: bad["orphans"] += 1
    elif t(r["placed_at"]) < signup[c]: bad["time_order"] += 1
n = 0
for r in rows(d, "refunds"):
    n += 1
    o = orders.get(int(r["order_id"]))
    if o is None: bad["orphans"] += 1; continue
    if int(r["amount_cents"]) > o[0]: bad["refund_over_order"] += 1
    if t(r["created_at"]) < o[1]: bad["time_order"] += 1
print(json.dumps({"rows": len(signup) + len(orders) + n, **bad}))
