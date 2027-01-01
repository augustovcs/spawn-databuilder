#!/usr/bin/env bash
# Checks the generation guard: bash tests/guard_hook.sh
set -u
HOOK="$(cd "$(dirname "$0")/.." && pwd)/scripts/guard-generate.sh"
fail=0
check() { # expected, permission mode, command
  got="$(printf '{"tool_name":"Bash","permission_mode":"%s","tool_input":{"command":"%s"}}' "$2" "$3" | SPAWN_UNATTENDED= bash "$HOOK" | grep -oE '"permissionDecision":"[a-z]+"' | cut -d'"' -f4)"
  [ "${got:-pass}" = "$1" ] || { echo "FAIL expected $1 got ${got:-pass}: [$2] $3"; fail=1; }
}
BUILD='cargo build --release --features unattended'
check ask default "$BUILD"
check ask acceptEdits "$BUILD"
check deny bypassPermissions "$BUILD"
check deny auto "$BUILD"
check deny dontAsk "$BUILD"
check deny "" "$BUILD"
check pass default 'curl -s http://127.0.0.1:47613/generate -d @job.json'
check pass default 'python scripts/delegate.py --work w --request w/request.md'
check pass default 'grep -rn unattended docs'
got="$(printf '{"permission_mode":"default","tool_input":{"command":"%s"}}' "$BUILD" | SPAWN_UNATTENDED=1 bash "$HOOK")"
[ -z "$got" ] || { echo "FAIL unattended should pass: $got"; fail=1; }
[ $fail = 0 ] && echo "guard hook: all checks passed"
exit $fail
