"""Same checks for every contestant: python check_agents.py <work dir>"""
import json, sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from datetime import datetime, timezone
import csv

def rows(d, n):
    p = d / f"{n}.jsonl"
    if p.exists():
        return [json.loads(l) for l in p.open(encoding="utf-8")]
    p = d / f"{n}.csv"
    return list(csv.DictReader(p.open(encoding="utf-8", newline=""))) if p.exists() else []

def t(s):
    d = datetime.fromisoformat(s.replace("Z", "+00:00"))
    return (d if d.tzinfo else d.replace(tzinfo=timezone.utc)).timestamp()  # no zone means UTC
for arm in sorted(pathlib.Path(sys.argv[1]).iterdir()):
    out = arm / "out"
    c, o, r = (rows(out, n) for n in ("customers", "orders", "refunds"))
    bad = {}
    def hit(k, cond):
        if cond: bad[k] = bad.get(k, 0) + 1
    hit("count", len(c) != 200 or len(o) != 1000 or not 70 <= len(r) <= 130)
    cu = {int(x["id"]): t(x["signup_date"]) for x in c}
    od = {int(x["id"]): x for x in o}
    hit("dup_id", len(cu) != len(c) or len(od) != len(o))
    emails = [x["email"] for x in c]
    hit("email", len(set(emails)) != len(emails) or not all(e.endswith("@example.com") for e in emails))
    for x in c: hit("signup_2025", not x["signup_date"].startswith("2025"))
    for x in o:
        s = cu.get(int(x["customer_id"]))
        hit("orphan", s is None)
        if s is not None: hit("date_rule", not 0 < t(x["placed_at"]) - s <= 90 * 86400)
        hit("status", x["status"] not in ("new", "paid", "shipped"))
        hit("total", not 500 <= int(x["total_cents"]) <= 50000)
    for ids in (cu.keys(), od.keys(), (int(x["id"]) for x in r)):
        ids = sorted(ids)
        hit("ids_not_from_1", ids != list(range(1, len(ids) + 1)))
    seen = set()
    for x in r:
        y = od.get(int(x["order_id"]))
        hit("orphan", y is None)
        hit("two_refunds", x["order_id"] in seen); seen.add(x["order_id"])
        if y:
            hit("refund_over_order", int(x["amount_cents"]) > int(y["total_cents"]))
            hit("date_rule", t(x["created_at"]) <= t(y["placed_at"]))
    size = sum(f.stat().st_size for f in out.glob("*") if f.suffix in (".jsonl", ".csv"))
    res = arm / "result.json"
    m = json.loads(res.read_text(encoding="utf-8")) if res.exists() and res.stat().st_size else None
    print(f"== {arm.name}: rows {len(c)}/{len(o)}/{len(r)} kb {size//1024} violations {bad or 'none'}")
    if m:
        u = m.get("usage", {})
        inp = u.get("input_tokens", 0) + u.get("cache_creation_input_tokens", 0) + u.get("cache_read_input_tokens", 0)
        print(f"   {m.get('duration_ms',0)/1000:.0f}s turns {m.get('num_turns')} in_tok {inp} out_tok {u.get('output_tokens')} usd {m.get('total_cost_usd',0):.2f} error={m.get('is_error')} denied={len(m.get('permission_denials') or [])}")
        print("   " + str(m.get("result", "")).replace("\n", "\n   ")[:900])
