#!/usr/bin/env bash
# PreToolUse hook: a call to Spawn's /generate needs a person's yes in Claude Code's own prompt.
# "ask" only where the prompt reaches a person; every other permission mode is denied.
# shortcut: this reads the command text, so a URL built from pieces or a separate script is not seen;
# move the approval into the service if that has to be covered too.
set -u
input="$(cat)"

# set by whoever starts Claude Code (eval runs, CI); a command inside the session cannot change it
[ -n "${SPAWN_UNATTENDED:-}" ] && exit 0

has() { printf '%s' "$input" | grep -qiE "$1"; }
calls_generate() { has '/generate([^A-Za-z0-9_.-]|$)' && has 'curl|wget|http|Invoke-|urllib|requests'; }
# the build without the service's approval window
builds_unattended() { has 'unattended' && has 'cargo|--features'; }
# a worker spends tokens and generates on the user's behalf
starts_worker() { has 'delegate\.py'; }
calls_generate || builds_unattended || starts_worker || exit 0

mode="$(printf '%s' "$input" | grep -oE '"permission_mode" *: *"[^"]*"' | head -1 | sed -E 's/.*: *"//; s/"$//')"
case "$mode" in
  default | acceptEdits | plan)
    decision=ask
    reason="Spawn is about to start a worker or generate data. Approve only if this is what you asked for, and for a generation only if you saw the plan (tables, rows, size)."
    ;;
  *)
    decision=deny
    reason="Spawn generates data only after a person approves it, and permission mode '${mode:-unknown}' does not ask a person. Tell the user to switch to the default mode (shift+tab) and ask again. Do not look for another way to call the service."
    ;;
esac
reason="${reason//\'/}"
printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"%s","permissionDecisionReason":"%s"}}\n' "$decision" "$reason"
