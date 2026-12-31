"""Baseline: the script a developer would write by hand with Faker."""
import json, random, sys
from datetime import datetime, timedelta, timezone
from faker import Faker

out, scale = sys.argv[1], float(sys.argv[2])
Faker.seed(1); random.seed(1); fake = Faker()
n_customers, n_orders = int(100_000 * scale), int(500_000 * scale)
start = datetime(2025, 1, 1, tzinfo=timezone.utc)
iso = lambda d: d.strftime("%Y-%m-%dT%H:%M:%SZ")

signups = []
with open(f"{out}/customers.jsonl", "w") as f:
    for i in range(1, n_customers + 1):
        s = start + timedelta(seconds=random.randrange(364 * 86400))
        signups.append(s)
        f.write(json.dumps({"id": i, "name": fake.name(), "email": f"u{i}@example.com", "signup_date": iso(s)}) + "\n")
with open(f"{out}/orders.jsonl", "w") as o, open(f"{out}/refunds.jsonl", "w") as r:
    refunds = 0
    for i in range(1, n_orders + 1):
        c = int(n_customers ** random.random())  # skewed, like zipf
        placed = signups[c - 1] + timedelta(seconds=random.randrange(60, 90 * 86400))
        total = random.randint(500, 50_000)
        o.write(json.dumps({"id": i, "customer_id": c, "placed_at": iso(placed), "status": random.choice(["new", "paid", "shipped"]), "total_cents": total}) + "\n")
        if random.random() < 0.1:
            refunds += 1
            when = placed + timedelta(seconds=random.randrange(3600, 30 * 86400))
            r.write(json.dumps({"id": refunds, "order_id": i, "amount_cents": int(total * random.uniform(0.1, 1)), "created_at": iso(when)}) + "\n")
