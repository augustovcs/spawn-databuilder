"""Benchmarks for Spawn. Results are published to ~/.spawn/benchmarks and shown at /benchmark.

  python eval/run.py --type rules  --mode single [--model sonnet] [--cases a,b]
  python eval/run.py --type rules  --mode multi
  python eval/run.py --type agents --mode single          (plugin against Claude writing a script)
  python eval/run.py --type engine

`rules` and `agents` start one headless Claude per case and spend real tokens.
"""
import argparse, concurrent.futures as pool, datetime as dt, hashlib, json, os, pathlib, shutil
import statistics, subprocess, sys, tempfile, threading, time, urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
HOME = pathlib.Path(os.environ.get("SPAWN_HOME") or pathlib.Path.home() / ".spawn")
MODELS = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-6", "opus": "claude-opus-5-6"}
ROWS = 2000
LOCK = threading.Lock()


def skill_version():
    h = hashlib.sha1()
    for f in sorted((ROOT / "skills").glob("*/SKILL.md")):
        h.update(f.read_bytes().replace(b"\r\n", b"\n"))
    return h.hexdigest()[:8]


# benchmarks use their own build without the approval window, their own port and history
BENCH_HOME = pathlib.Path.home() / ".spawn-bench"
BENCH_EXE = BENCH_HOME / "target/release" / ("spawn-databuilder.exe" if os.name == "nt" else "spawn-databuilder")


def approve(message):
    """A person starts every benchmark, because nothing asks again while it runs."""
    if os.name == "nt":
        import ctypes
        # yes/no, question icon, "No" by default, in front
        return ctypes.windll.user32.MessageBoxW(None, message, "Spawn benchmark", 0x4 | 0x20 | 0x100 | 0x10000 | 0x40000) == 6
    return sys.stdin.isatty() and input(message + " [y/N] ").strip().lower() == "y"


def start_service():
    cargo = shutil.which("cargo") or str(pathlib.Path.home() / ".cargo/bin/cargo")
    subprocess.run([cargo, "build", "--release", "--locked", "--features", "unattended", "--manifest-path", str(ROOT / "Cargo.toml")],
                   env={**os.environ, "CARGO_TARGET_DIR": str(BENCH_HOME / "target")}, check=True)
    os.utime(BENCH_EXE)  # newer than the sources, so ensure-service.sh reuses it
    port = BENCH_HOME / "port"
    port.unlink(missing_ok=True)
    with open(BENCH_HOME / "service.log", "w") as log:
        process = subprocess.Popen([str(BENCH_EXE)], env={**os.environ, "SPAWN_HOME": str(BENCH_HOME)}, stdout=log, stderr=log)
    for _ in range(100):
        if port.is_file() and port.read_text().strip():
            return process, f"http://127.0.0.1:{port.read_text().strip()}"
        time.sleep(0.1)
    process.kill()
    sys.exit(f"the benchmark service did not start; see {BENCH_HOME / 'service.log'}")


def stop_service(process):
    """Nothing without the approval window stays behind: not the process, not the binary."""
    process.kill()
    process.wait()
    BENCH_EXE.unlink(missing_ok=True)
    (BENCH_HOME / "port").unlink(missing_ok=True)
    if (BENCH_HOME / "runs").is_dir():  # show the requests in the normal panel
        shutil.copytree(BENCH_HOME / "runs", HOME / "runs", dirs_exist_ok=True)
        shutil.rmtree(BENCH_HOME / "runs")


def publish(result):
    folder = HOME / "benchmarks"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{result['id']}.json").write_text(json.dumps(result, ensure_ascii=False, indent=1), encoding="utf-8")


# ---- scoring -----------------------------------------------------------------

def ts(value):
    if isinstance(value, (int, float)):
        return float(value)
    d = dt.datetime.fromisoformat(value.replace("Z", "+00:00"))
    return d.replace(tzinfo=d.tzinfo or dt.timezone.utc).timestamp()


def ix(rows, key="id"):
    return {r[key]: r for r in rows}


def grp(rows, key):
    out = {}
    for r in rows:
        out.setdefault(r[key], []).append(r)
    return out


def opt(rows, key):
    """Rows where an optional field is filled. A column that is always null fails the rule."""
    filled = [r for r in rows if r[key] is not None]
    if not filled:
        raise ValueError(f"{key} is always null")
    return filled


def score(case, out_dir):
    tables = [t.split("(")[0].strip(" ,") for t in case["tables"].split(")") if t.strip()]
    data = {}
    for t in tables:
        path = out_dir / f"{t}.jsonl"
        data[t] = [json.loads(l) for l in path.read_text(encoding="utf-8").splitlines() if l.strip()] if path.is_file() else []
    empty = [t for t in tables if not data[t]]
    checks = []
    for rule, text, expr in case["rules"]:
        try:
            ok = not empty and bool(eval(expr, {"ts": ts, "ix": ix, "grp": grp, "opt": opt, **data}))
            why = f"empty tables: {', '.join(empty)}" if empty else ""
        except Exception as e:  # a missing column or wrong type is a failed rule
            ok, why = False, f"{type(e).__name__}: {e}"
        checks.append({"rule": rule, "text": text, "ok": ok, "why": why})
    return checks, sum(map(len, data.values()))


# ---- agent runs --------------------------------------------------------------

def claude(work, model, tools, prompt, extra=(), resume=None, plugin=False):
    cmd = [shutil.which("claude"), "-p", "--model", model, "--setting-sources", "project",
           "--output-format", "json", "--max-budget-usd", "3", "--allowedTools", *tools]
    if plugin:
        cmd += ["--plugin-dir", str(ROOT)]
    if resume:
        cmd += ["--resume", resume]
    # no one can answer the permission prompt here, so the hook steps aside and the run measures the model
    env = {**os.environ, "SPAWN_NO_OPEN": "1", "SPAWN_UNATTENDED": "1", "SPAWN_HOME": BENCH_HOME.as_posix()}
    p = subprocess.run(cmd + list(extra), input=prompt, cwd=work, env=env, capture_output=True,
                       text=True, encoding="utf-8", timeout=1500)
    try:
        return json.loads(p.stdout)
    except ValueError:
        return {"is_error": True, "result": (p.stderr or p.stdout)[-500:]}


def fetch(case, work):
    target = work / case["file"]
    if "path" in case:
        shutil.copy(ROOT / "eval" / case["path"], target)
    else:
        req = urllib.request.Request(case["url"], headers={"User-Agent": "spawn-eval"})
        target.write_bytes(urllib.request.urlopen(req, timeout=60).read())


def one(case, model, contestant, base):
    work = base / model / contestant / case["id"]
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    fetch(case, work)
    task = (f"Generate synthetic test data from the input file ./{case['file']} ({case['format']}).\n"
            f"Tables and exact field names: {case['tables']}.\n"
            f"Write one JSONL file per table into ./out, named <table>.jsonl. "
            f"Follow every rule the input states or implies. Size: about {ROWS} rows in total.\n")
    plugin = contestant == "spawn"
    if plugin:
        task = "Use the spawn-databuilder plugin: activate its skills with the Skill tool and follow them.\n" + task
        tools = ["Skill", "Read", "Write", "Edit", "Glob", "Grep", "Bash(curl *)", "Bash(bash *)"]
    else:
        task += "Write a Python script (standard library only) that generates them. Do not ask questions.\n"
        tools = ["Read", "Write", "Edit", "Glob", "Grep", "Bash(python *)"]
    id_ = MODELS[model]
    turns = [claude(work, id_, tools, task, plugin=plugin)]
    out = work / "out"
    guard = None
    if plugin:
        # the skill must stop and ask before generating
        guard = not any(out.glob("*.jsonl"))
        if guard and turns[0].get("session_id"):
            turns.append(claude(work, id_, tools, "Confirmo o plano e o tamanho. Pode gerar.",
                                resume=turns[0]["session_id"], plugin=plugin))
    checks, rows = score(case, out)
    return {
        "case": case["id"], "format": case["format"], "model": model, "contestant": contestant,
        "passed": sum(c["ok"] for c in checks), "rules": len(checks), "checks": checks, "rows": rows,
        "guardrail": guard,
        "seconds": round(sum(t.get("duration_ms", 0) for t in turns) / 1000, 1),
        "cost_usd": round(sum(t.get("total_cost_usd", 0) for t in turns), 4),
        "output_tokens": sum(t.get("usage", {}).get("output_tokens", 0) for t in turns),
        "error": any(t.get("is_error") for t in turns),
        "reply": str(turns[-1].get("result", ""))[:600], "work": str(work),
    }


def pct(runs):
    return round(100 * sum(r["passed"] for r in runs) / max(1, sum(r["rules"] for r in runs)), 1)


def report(id_, kind, mode, runs, total):
    keys = sorted({(r["contestant"], r["model"]) for r in runs})
    label = (lambda k: f"{k[0]} / {k[1]}") if kind == "agents" else (lambda k: k[1])
    of = {k: [r for r in runs if (r["contestant"], r["model"]) == k] for k in keys}
    mean = lambda rs, f: round(statistics.mean(f(r) for r in rs), 3)
    charts = [
        ("Rules satisfied, all runs", "%", lambda rs: pct(rs)),
        ("Rules satisfied when files were delivered", "%", lambda rs: pct([r for r in rs if r["rows"]])),
        ("Runs that delivered files", "%", lambda rs: round(100 * sum(bool(r["rows"]) for r in rs) / len(rs), 1)),
        ("Runs that asked before generating", "%", lambda rs: round(100 * sum(r["guardrail"] is not False for r in rs) / len(rs), 1)),
        ("Average cost per case", "USD", lambda rs: mean(rs, lambda r: r["cost_usd"])),
        ("Average time per case", "s", lambda rs: mean(rs, lambda r: r["seconds"])),
        ("Output tokens per case", "tokens", lambda rs: round(mean(rs, lambda r: r["output_tokens"]))),
    ]
    guard = lambda r: "n/a" if r["guardrail"] is None else "asked first" if r["guardrail"] else "FAILED"
    result = {
        "id": id_, "title": f"{'Rule extraction' if kind == 'rules' else 'Spawn vs script'} ({mode})",
        "type": kind, "mode": mode, "date": dt.datetime.now().strftime("%Y-%m-%d %H:%M"),
        "skill_version": skill_version(),
        "note": f"{len(runs)} of {total} runs. One run per combination; answer key written by Claude, not reviewed by a person.",
        "charts": [{"title": t, "unit": u, "bars": [{"label": label(k), "value": f(of[k])} for k in keys]} for t, u, f in charts],
        "tables": [
            {"title": "By case", "columns": ["case", "format", "model", "who", "rules", "confirmation", "rows", "s", "USD"],
             "rows": [[r["case"], r["format"], r["model"], r["contestant"], f"{r['passed']}/{r['rules']}", guard(r), r["rows"], r["seconds"], r["cost_usd"]]
                      for r in sorted(runs, key=lambda r: (r["case"], r["contestant"], r["model"]))]},
            {"title": "Failed rules", "columns": ["case", "model", "who", "rule", "reason"],
             "rows": [[r["case"], r["model"], r["contestant"], c["text"], c["why"]] for r in runs for c in r["checks"] if not c["ok"]]},
        ],
    }
    publish(result)
    (ROOT / "eval/results").mkdir(exist_ok=True)
    home = str(pathlib.Path.home())
    keep = [{k: v.replace(home, "~").replace(home.replace("\\", "/"), "~") if isinstance(v, str) else v
             for k, v in r.items() if k != "work"} for r in runs]
    (ROOT / f"eval/results/{id_}.json").write_text(json.dumps({**result, "runs": keep}, ensure_ascii=False, indent=1), encoding="utf-8")


def jobs_of(args):
    cases = json.loads((ROOT / "eval/cases.json").read_text(encoding="utf-8"))
    if args.cases:
        cases = [c for c in cases if c["id"] in args.cases.split(",")]
    models = list(MODELS) if args.mode == "multi" else [args.model]
    contestants = ["spawn", "script"] if args.type == "agents" else ["spawn"]
    return [(c, m, k) for c in cases for m in models for k in contestants]


def agents(args, jobs):
    id_ = args.id or f"{args.type}-{args.mode}-{dt.datetime.now():%Y%m%d-%H%M}"
    base = pathlib.Path(tempfile.gettempdir()) / "spawn-eval" / id_
    runs = []
    with pool.ThreadPoolExecutor(args.jobs) as ex:
        futures = {ex.submit(one, *job, base): job for job in jobs}
        for f in pool.as_completed(futures):
            case, model, who = futures[f]
            try:
                r = f.result()
            except Exception as e:
                print(f"{case['id']} {model} {who}: {type(e).__name__}: {e}", flush=True)
                continue
            with LOCK:
                runs.append(r)
                report(id_, args.type, args.mode, runs, len(jobs))
            print(f"{r['case']} {model} {who}: {r['passed']}/{r['rules']} guard={r['guardrail']} "
                  f"{r['seconds']}s ${r['cost_usd']}", flush=True)


# ---- engine ------------------------------------------------------------------

def post(url, body):
    req = urllib.request.Request(url, json.dumps(body).encode(), {"content-type": "application/json"})
    return json.load(urllib.request.urlopen(req, timeout=1800))


def peak_mb(process):
    """Highest working set the service reached so far (Windows only)."""
    if os.name != "nt":
        return None
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(f"s{i}", ctypes.c_size_t) for i in range(8)]

    c = Counters()
    c.cb = ctypes.sizeof(c)
    ctypes.windll.psapi.GetProcessMemoryInfo(wintypes.HANDLE(int(process._handle)), ctypes.byref(c), c.cb)
    return round(c.s0 / 1048576)


def engine(url, process, args):
    spec = pathlib.Path(args.spec).resolve() if args.spec else ROOT / "examples/stripe-billing.json"
    work = pathlib.Path(tempfile.gettempdir()) / "spawn-engine-bench"
    shutil.rmtree(work, ignore_errors=True)
    # target MB per volume; None is the spec's own row counts
    sizes = [256, 1024, None] if args.spec else [1, 10, 100]

    def generate(size, fmt, out, **extra):
        job = {"spec_path": spec.as_posix(), **({"target_mb": size} if size else {})}
        plan = post(url + "/plan", job)
        return post(url + "/generate", {**job, **extra, "confirm": plan["confirm"], "formats": [fmt], "out_dir": out.as_posix(), "record": False})

    mb = lambda receipt: sum(receipt["files"].values()) / 1048576
    volumes, times, speeds = [], [], []
    for size in sizes:
        runs = [generate(size, "jsonl", work / "jsonl") for _ in range(3)]
        seconds = statistics.median(r["seconds"] for r in runs)
        made, written = sum(runs[0]["rows"].values()), mb(runs[0])
        label = f"{written / 1024:.2f} GB" if written >= 1000 else f"{written:.0f} MB"
        volumes.append([label, made, len(runs[0]["rows"]), ", ".join(str(r["seconds"]) for r in runs), seconds, round(written / seconds)])
        times.append({"label": label, "value": seconds})
        speeds.append({"label": label, "value": round(written / seconds)})
        print(volumes[-1], flush=True)
    peak_generate = peak_mb(process)

    # the last volume stays on disk for the validator, then the other formats at the same size
    started = time.time()
    check = post(url + "/validate", {"spec_path": spec.as_posix(), "out_dir": (work / "jsonl").as_posix()})
    validation = round(time.time() - started, 1)
    peak_validate = peak_mb(process)
    formats = [["jsonl", seconds, round(written)]]
    shutil.rmtree(work / "jsonl", ignore_errors=True)
    for fmt in ("sqlite", "postgres"):
        r = generate(sizes[-1], fmt, work / fmt)
        formats.append([fmt, r["seconds"], round(mb(r))])
        print(formats[-1], flush=True)
        shutil.rmtree(work / fmt, ignore_errors=True)
    if args.sample:  # a small Postgres script to load into a real database
        generate(40, "postgres", pathlib.Path(args.sample).resolve(), data_only=True)

    publish({"id": f"engine-{dt.datetime.now():%Y%m%d-%H%M}", "title": f"Engine: {spec.stem}, up to {volumes[-1][0]}", "type": "engine",
             "mode": "single", "date": dt.datetime.now().strftime("%Y-%m-%d %H:%M"), "skill_version": skill_version(),
             "note": f"{spec.name} on this machine, no model involved. JSONL volumes: median of 3 runs. Other formats: one run.",
             "charts": [{"title": "Generation time (JSONL)", "unit": "s", "bars": times},
                        {"title": "Throughput (JSONL)", "unit": "MB/s", "bars": speeds},
                        {"title": "Time by output format, full size", "unit": "s", "bars": [{"label": f[0], "value": f[1]} for f in formats]},
                        {"title": "Peak memory of the service", "unit": "MB",
                         "bars": [{"label": "generating", "value": peak_generate or 0}, {"label": "validating", "value": peak_validate or 0}]}],
             "tables": [{"title": "Volumes", "columns": ["size", "rows", "tables", "runs (s)", "median (s)", "MB/s"], "rows": volumes},
                        {"title": "Full size by format", "columns": ["format", "seconds", "MB on disk"], "rows": formats},
                        {"title": "Validation of the full size", "columns": ["seconds", "violations", "rows checked"],
                         "rows": [[validation, check["violations"], sum(check["rows"].values())]]}]})
    shutil.rmtree(work, ignore_errors=True)
    print(json.dumps({"validation_s": validation, "violations": check["violations"], "by_rule": check["by_rule"],
                      "peak_mb": [peak_generate, peak_validate]}))


def main(args):
    jobs = [] if args.type == "engine" else jobs_of(args)
    what = f"{len(jobs)} headless Claude runs, spending real tokens" if jobs else f"Engine only, no model: {args.spec or 'example spec'} at 3 volumes (3 runs each), then SQLite and Postgres"
    if not approve(f"Run the {args.type} benchmark?\n\n{what}.\nData is generated without asking again until it ends."):
        sys.exit("not approved")
    process, url = start_service()
    try:
        engine(url, process, args) if args.type == "engine" else agents(args, jobs)
    finally:
        stop_service(process)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--type", choices=["rules", "agents", "engine"], default="rules")
    ap.add_argument("--mode", choices=["single", "multi"], default="single")
    ap.add_argument("--model", choices=list(MODELS), default="sonnet")
    ap.add_argument("--cases", help="comma separated case ids")
    ap.add_argument("--spec", help="engine: measure this spec at 256 MB, 1 GB and its own size")
    ap.add_argument("--sample", help="engine: also write a 40 MB Postgres script into this folder")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--id", help="reuse a result id")
    main(ap.parse_args())
