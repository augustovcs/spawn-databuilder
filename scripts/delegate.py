"""Runs the Spawn worker: an isolated `claude -p` that has this plugin and nothing else of the user's.
Prints one line per step, so the session that asked can relay it.

  python delegate.py --work DIR --request request.md     start (activates /spawn-databuilder:build-dataset)
  python delegate.py --work DIR --reply "the user's yes"  continue the same worker
"""
import argparse, json, os, pathlib, shutil, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKILL = "spawn-databuilder:build-dataset"
TOOLS = ["Skill", "Read", "Write", "Edit", "Glob", "Grep"] + [f"Bash({c} *)" for c in
         ("curl", "bash", "python", "psql", "docker exec", "cat", "echo", "ls", "pwd", "cd", "head", "tail", "wc", "grep", "du", "df", "mkdir", "cp")]


def line(text, limit=400):
    text = " ".join(str(text).split())
    print("[worker] " + (text if len(text) <= limit else text[: limit - 1] + "…"), flush=True)


def show(event, work):
    kind = event.get("type")
    if kind == "system" and event.get("subtype") == "init":
        loaded = SKILL in event.get("slash_commands", [])
        line(f"started: model {event.get('model')}, skill /{SKILL} {'available' if loaded else 'NOT FOUND'}")
    elif kind == "assistant":
        for part in event["message"].get("content", []):
            if part.get("type") == "text" and part["text"].strip():
                line("says: " + part["text"])
            elif part.get("type") == "tool_use":
                name, args = part["name"], part.get("input", {})
                if name == "Skill":
                    line(f"activates skill {args.get('skill')}")
                elif name in ("Bash", "PowerShell"):
                    line("runs: " + (args.get("description") or args.get("command", "")), 160)
                elif name in ("Write", "Edit"):
                    line(f"writes {args.get('file_path')}", 160)
    elif kind == "user":
        for part in event.get("message", {}).get("content", []):
            if isinstance(part, dict) and part.get("is_error"):
                line(f"step failed: {part.get('content')}", 220)
    elif kind == "result":
        (work / "session.txt").write_text(event.get("session_id", ""), encoding="utf-8")
        (work / "reply.md").write_text(event.get("result") or "", encoding="utf-8")
        denied = [d.get("tool_name") for d in event.get("permission_denials", [])]
        line(f"stopped: {event.get('subtype')}, {event.get('num_turns')} turns, US$ {event.get('total_cost_usd', 0):.2f}, "
             f"{round(event.get('duration_ms', 0) / 1000)} s" + (f", denied: {denied}" if denied else ""))
        line(f"full reply in {work / 'reply.md'}", 300)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True, help="a folder for this request")
    how = ap.add_mutually_exclusive_group(required=True)
    how.add_argument("--request", help="file with the user's request")
    how.add_argument("--reply", help="the user's answer to the worker's question")
    ap.add_argument("--model", default="claude-sonnet-5-6")
    ap.add_argument("--budget", default="8", help="USD limit for this turn")
    args = ap.parse_args()
    work = pathlib.Path(args.work).resolve()
    work.mkdir(parents=True, exist_ok=True)

    cmd = [shutil.which("claude"), "-p", "--model", args.model, "--plugin-dir", str(ROOT), "--setting-sources", "project",
           "--output-format", "stream-json", "--verbose", "--max-budget-usd", args.budget, "--allowedTools", *TOOLS]
    if args.reply:
        cmd += ["--resume", (work / "session.txt").read_text(encoding="utf-8").strip()]
        prompt = args.reply
    else:
        prompt = f"/{SKILL} " + pathlib.Path(args.request).read_text(encoding="utf-8")
    # The permission prompt of the plugin hook has nobody to answer it in here. The person is asked by the
    # session that started this script (same hook) and by the window the service opens before writing.
    env = {**os.environ, "SPAWN_UNATTENDED": "1", "SPAWN_NO_OPEN": "1",
           "BASH_DEFAULT_TIMEOUT_MS": "600000", "BASH_MAX_TIMEOUT_MS": "600000"}
    process = subprocess.Popen(cmd, cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               text=True, encoding="utf-8", errors="replace")
    process.stdin.write(prompt)
    process.stdin.close()
    with open(work / "stream.jsonl", "a", encoding="utf-8") as log:
        for raw in process.stdout:
            log.write(raw)
            try:
                show(json.loads(raw), work)
            except (ValueError, KeyError, TypeError):
                line(raw, 300)
    code = process.wait()
    if code:
        line(f"claude exited with code {code}")
    sys.exit(code)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
