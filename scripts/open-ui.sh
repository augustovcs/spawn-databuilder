#!/usr/bin/env bash
# Opens a page of the local panel in Chrome (default browser if Chrome is missing).
# Usage: open-ui.sh /graph   (or a full http://127.0.0.1:<port>/... URL)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
case "${1:-/graph}" in
  http://127.0.0.1:*) URL="$1" ;;
  /*) URL="$(bash "$ROOT/scripts/ensure-service.sh")$1" ;;
  *) echo "usage: open-ui.sh /graph|/benchmark" >&2; exit 2 ;;
esac
echo "$URL"
[ -n "${SPAWN_NO_OPEN:-}" ] && exit 0
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) powershell.exe -NoProfile -Command "try { Start-Process chrome '$URL' } catch { Start-Process '$URL' }" ;;
  Darwin) open -a "Google Chrome" "$URL" 2>/dev/null || open "$URL" ;;
  *) { command -v google-chrome >/dev/null && google-chrome "$URL" >/dev/null 2>&1 & } || xdg-open "$URL" ;;
esac
