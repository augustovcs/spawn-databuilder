#!/usr/bin/env bash
# Runs one headless Claude per contestant with the same task. Usage: run.sh <work dir> <python with faker> [arm...]
set -u
export SPAWN_UNATTENDED=1 SPAWN_NO_OPEN=1
HERE="$(cd "$(dirname "$0")" && pwd)"
PLUGIN="$(cd "$HERE/../.." && (pwd -W 2>/dev/null || pwd))"
W="$1"; PY="$2"; shift 2
run() {
  arm="$1"; shift
  mkdir -p "$W/$arm"; cd "$W/$arm" || exit 1
  { sed "s#FAKER_PYTHON#$PY#g" "$HERE/$arm.txt"; echo; cat "$HERE/task.txt"; } >prompt.txt
  claude -p --model claude-sonnet-5-6 --setting-sources project --output-format json --max-budget-usd 3 \
    "$@" <prompt.txt >result.json 2>stderr.txt
  echo "$arm exit=$?"
}
for arm in "${@:-claude-direct claude-script faker mockdata spawn}"; do
  for a in $arm; do
    case $a in
      claude-direct) run $a --allowedTools Read Write & ;;
      claude-script) run $a --allowedTools Read Write Edit "Bash(python *)" & ;;
      faker) run $a --allowedTools Read Write Edit "Bash($PY *)" & ;;
      mockdata) run $a --allowedTools Read Write Edit "Bash(bash mockdata.sh *)" & ;;
      spawn) run $a --plugin-dir "$PLUGIN" --allowedTools Skill Read Write Edit "Bash(curl *)" "Bash(bash *ensure-service.sh*)" & ;;
    esac
  done
done
wait
