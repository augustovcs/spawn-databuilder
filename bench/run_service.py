"""Starts the service inside the container, generates once, prints seconds and peak memory."""
import json, os, subprocess, sys, time, urllib.error, urllib.request

out, scale = sys.argv[1], float(sys.argv[2])
# the clock includes starting the process, like the other tools
t = time.time()
p = subprocess.Popen(["/bin-vol/spawn-databuilder"], stdout=subprocess.DEVNULL, env={**os.environ, "SPAWN_PORT": "7878"})
while True:
    try:
        urllib.request.urlopen("http://127.0.0.1:7878/health").read()
        break
    except OSError:
        time.sleep(0.005)
body = {"spec_path": "/bench/shop.spec.json", "out_dir": out, "formats": ["jsonl"], "scale": scale}
def post(path, body):
    req = urllib.request.Request("http://127.0.0.1:7878" + path, json.dumps(body).encode(), {"content-type": "application/json"})
    return json.load(urllib.request.urlopen(req))


plan = post("/plan", body)
post("/generate", {**body, "confirm": plan["confirm"], "record": False})
print(f"{time.time() - t:.2f}", end="")
p.kill()
