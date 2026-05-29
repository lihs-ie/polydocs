#!/usr/bin/env bash
# PreToolUse(Bash) — combined destructive-operation guard and
# verify-before-completion gate for git commit / git push / gh pr create.
# Exit codes: 0 allow / 2 block.

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"

CMD="$(json_get '.tool_input.command')"
[ -n "${CMD}" ] || exit 0

# --- 1. Destructive operations -------------------------------------------------
deny() {
  log_block "$1"
  log_block "Command: ${CMD}"
  log_block "If you really mean it, re-run after explicit user confirmation or set POLYDOCS_ALLOW_DESTRUCTIVE=1."
  exit 2
}

if [ "${POLYDOCS_ALLOW_DESTRUCTIVE:-0}" != "1" ]; then
  case "${CMD}" in
    *"git push"*"--force"*|*"git push"*" -f"*|*"git push -f"*)
      deny "git push --force is disabled by guard." ;;
    *"git reset --hard"*)
      deny "git reset --hard is disabled by guard." ;;
    *"git clean -f"*|*"git clean -fd"*|*"git clean -df"*)
      deny "git clean -f is disabled by guard." ;;
    *"git branch -D"*)
      deny "git branch -D is disabled by guard." ;;
    *"git checkout --"*|*"git restore ."*|*"git restore --"*)
      deny "Destructive git restore/checkout is disabled by guard." ;;
  esac
  # rm -rf / (root) — strict: only when the slash is the entire target arg.
  if echo "${CMD}" | grep -qE '\brm[[:space:]]+-[rRfF]{2,3}[[:space:]]+/([[:space:]]+(-|$)|$)'; then
    deny "rm -rf / (root) is disabled by guard."
  fi
  # rm of *.backup / *.orig / *.pre-* without a prior cat per CLAUDE.md.
  if echo "${CMD}" | grep -qE '(^|[[:space:];|&])rm([[:space:]]|$)' \
     && echo "${CMD}" | grep -qE '\.(backup|orig)([[:space:]/;|&]|$)|\.pre-[A-Za-z0-9_-]+'; then
    deny "Per CLAUDE.md, cat *.backup / *.orig / *.pre-* into the conversation before removing."
  fi
fi

# --- 2. verify-before-completion ----------------------------------------------
needs_verify=0
case "${CMD}" in
  *"git commit"*|*"git push"*|*"gh pr create"*|*"gh pr merge"*) needs_verify=1 ;;
esac

[ "${needs_verify}" -eq 1 ] || exit 0

# Escape hatch: explicit skip token in the command.
if echo "${CMD}" | grep -qE '\[skip-verify\]'; then
  log_warn "verify-before-completion skipped by [skip-verify] token in command."
  exit 0
fi
if [ "${POLYDOCS_SKIP_VERIFY:-0}" = "1" ]; then
  log_warn "verify-before-completion skipped by POLYDOCS_SKIP_VERIFY=1."
  exit 0
fi

if [ ! -f "${VERIFY_STATE_FILE}" ]; then
  log_block "verify-before-completion: no recent check state. Run Stop hook (let the assistant turn end) or 'pkf run check:all' first."
  exit 2
fi

if [ "$(have jq)" = "1" ]; then
  TS="$(jq -r '.timestamp // 0' < "${VERIFY_STATE_FILE}" 2>/dev/null || echo 0)"
  RC_FMT="$(jq -r '.fmt // 1' < "${VERIFY_STATE_FILE}" 2>/dev/null || echo 1)"
  RC_CLIPPY="$(jq -r '.clippy // 1' < "${VERIFY_STATE_FILE}" 2>/dev/null || echo 1)"
  RC_FITNESS="$(jq -r '.fitness // 1' < "${VERIFY_STATE_FILE}" 2>/dev/null || echo 1)"
  RC_TEST="$(jq -r '.test // 1' < "${VERIFY_STATE_FILE}" 2>/dev/null || echo 1)"
else
  log_warn "jq not available; cannot parse verify-state, allowing."
  exit 0
fi

NOW="$(date +%s)"
AGE=$(( NOW - TS ))
if [ "${AGE}" -gt 300 ]; then
  log_block "verify-before-completion: last check is ${AGE}s old (>300s). Re-run checks (let the assistant turn end / 'pkf run check:all') and retry."
  exit 2
fi

FAILED=""
[ "${RC_FMT}"     != "0" ] && FAILED="${FAILED} fmt(rc=${RC_FMT})"
[ "${RC_CLIPPY}"  != "0" ] && FAILED="${FAILED} clippy(rc=${RC_CLIPPY})"
[ "${RC_FITNESS}" =  "2" ] && FAILED="${FAILED} fitness(rc=${RC_FITNESS})"

if [ -n "${FAILED}" ]; then
  log_block "verify-before-completion: blocking on${FAILED}."
  log_block "Fix the issues then let Stop hook re-run, or append [skip-verify] to the command for emergencies."
  exit 2
fi

if [ "${RC_TEST}" != "0" ]; then
  log_warn "verify-before-completion: tests are red (rc=${RC_TEST}). Allowing because TDD Red is tolerated, but commit knowingly."
fi

exit 0
