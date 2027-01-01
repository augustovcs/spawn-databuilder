#!/usr/bin/env bash
# PreToolUse hook: the service's window is what approves a generation. This keeps a session from building
# the service without that window unless a person agrees.
# "ask" only where the prompt reaches a person; every other permission mode is denied.
# shortcut: this reads the command text, so a URL built from pieces or a separate script is not seen;
# move the approval into the service if that has to be covered too.
set -u
input="$(cat)"

# set by whoever starts Claude Code (eval runs, CI); a command inside the session cannot change it
[ -n "${SPAWN_UNATTENDED:-}" ] && exit 0

has() { printf '%s' "$input" | grep -qiE "$1"; }
# the build without the service's approval window
has 'unattended' && has 'cargo|--features' || exit 0

mode="$(printf '%s' "$input" | grep -oE '"permission_mode" *: *"[^"]*"' | head -1 | sed -E 's/.*: *"//; s/"$//')"
case "$mode" in
  default | acceptEdits | plan)
    decision=ask
    reason="This builds Spawn without its approval window: every generation after it runs unasked. Approve only if you want that."
    ;;
  *)
    decision=deny
    reason="Building Spawn without its approval window needs a person, and permission mode '${mode:-unknown}' does not ask one."
    ;;
esac
reason="${reason//\'/}"
printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"%s","permissionDecisionReason":"%s"}}\n' "$decision" "$reason"
