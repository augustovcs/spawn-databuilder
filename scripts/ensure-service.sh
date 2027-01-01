#!/usr/bin/env bash
# Starts the local spawn-databuilder service, compiling it on first use. Prints its URL.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HOME_DIR="${SPAWN_HOME:-$HOME/.spawn}"
EXE=spawn-databuilder
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) EXE=spawn-databuilder.exe ;; esac
BIN="$HOME_DIR/target/release/$EXE"

# rebuild when the sources changed (plugin update or extend-engine)
stale() { [ ! -x "$BIN" ] || [ -n "$(find "$ROOT/src" "$ROOT/Cargo.toml" "$ROOT/docs/SPEC.md" -newer "$BIN" -print -quit)" ]; }
# the service picks a free high port and writes it to this file
healthy() {
  [ -s "$HOME_DIR/port" ] || return 1
  URL="http://127.0.0.1:$(cat "$HOME_DIR/port")"
  curl -fs -m 2 "$URL/health" 2>/dev/null | grep -q '"name":"spawn-databuilder"'
}

if healthy && ! stale; then echo "$URL"; exit 0; fi
if healthy; then
  curl -fs -m 5 -H 'content-type: application/json' -d '{}' "$URL/shutdown" >/dev/null || true
  sleep 1
fi
mkdir -p "$HOME_DIR"
if stale; then
  CARGO="$(command -v cargo || true)"
  [ -n "$CARGO" ] || CARGO="$HOME/.cargo/bin/cargo"
  if [ ! -x "$CARGO" ] && [ ! -x "$CARGO.exe" ]; then
    echo "Rust is required to build the service. Install rustup from https://rustup.rs and retry." >&2
    exit 1
  fi
  echo "building spawn-databuilder service (first run takes a few minutes)..." >&2
  CARGO_TARGET_DIR="$HOME_DIR/target" "$CARGO" build --release --locked --manifest-path "$ROOT/Cargo.toml" >&2
  touch "$BIN"
fi
rm -f "$HOME_DIR/port"
nohup "$BIN" >"$HOME_DIR/service.log" 2>&1 &
for _ in $(seq 50); do
  healthy && { echo "$URL"; exit 0; }
  sleep 0.2
done
echo "service did not start; see $HOME_DIR/service.log" >&2
cat "$HOME_DIR/service.log" >&2
exit 1
