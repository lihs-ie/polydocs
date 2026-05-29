#!/usr/bin/env bash
# Stop hook — parallel fmt / clippy / test / fitness with per-task timeouts.
# Persists outcome to .claude/.verify-state.json so PreToolUse(git commit/push/gh pr create)
# can require recent passing checks. TDD Red is tolerated (test failure = warning).

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"
# shellcheck disable=SC1091
. "${LIB_DIR}/fitness.sh"

# Read any stop_hook_active flag — we still run, but skip if explicitly re-entered.
STOP_HOOK_ACTIVE="$(json_get '.stop_hook_active')"
if [ "${STOP_HOOK_ACTIVE}" = "true" ]; then
  exit 0
fi

CACHE_FMT="${HOOKS_CACHE_DIR}/last-fmt.log"
CACHE_CLIPPY="${HOOKS_CACHE_DIR}/last-clippy.log"
CACHE_TEST="${HOOKS_CACHE_DIR}/last-test.log"
CACHE_FITNESS="${HOOKS_CACHE_DIR}/last-fitness.log"

# Portable timeout: prefer GNU timeout / gtimeout, fall back to background+kill.
run_with_timeout() {
  local secs="$1"; shift
  if command -v timeout >/dev/null 2>&1; then
    timeout --preserve-status "${secs}" "$@"
    return $?
  fi
  if command -v gtimeout >/dev/null 2>&1; then
    gtimeout --preserve-status "${secs}" "$@"
    return $?
  fi
  "$@" &
  local pid=$!
  ( sleep "${secs}" && kill -TERM "${pid}" 2>/dev/null ) &
  local watcher=$!
  wait "${pid}" 2>/dev/null
  local rc=$?
  kill -TERM "${watcher}" 2>/dev/null || true
  return "${rc}"
}

task_fmt() {
  if [ "$(have cargo)" = "1" ] && workspace_ready; then
    ( cd "${REPO_ROOT}" && run_with_timeout 10 cargo fmt --all --check ) >"${CACHE_FMT}" 2>&1
    return $?
  fi
  printf 'cargo / workspace missing — skipped\n' >"${CACHE_FMT}"
  return 0
}

task_clippy() {
  if [ "$(have cargo)" = "1" ] && workspace_ready; then
    ( cd "${REPO_ROOT}" && run_with_timeout 120 cargo clippy --all-targets --workspace -- -D warnings ) >"${CACHE_CLIPPY}" 2>&1
    return $?
  fi
  printf 'cargo / workspace missing — skipped\n' >"${CACHE_CLIPPY}"
  return 0
}

task_test() {
  if [ "$(have cargo)" = "1" ] && workspace_ready; then
    if command -v cargo-nextest >/dev/null 2>&1 || cargo --list 2>/dev/null | grep -q nextest; then
      ( cd "${REPO_ROOT}" && run_with_timeout 180 cargo nextest run --workspace ) >"${CACHE_TEST}" 2>&1
    else
      ( cd "${REPO_ROOT}" && run_with_timeout 180 cargo test --workspace ) >"${CACHE_TEST}" 2>&1
    fi
    return $?
  fi
  printf 'cargo / workspace missing — skipped\n' >"${CACHE_TEST}"
  return 0
}

task_fitness() {
  ( HOOK_READ_STDIN=0 run_with_timeout 30 bash -c '. "$0"; run_all_fitness' "${LIB_DIR}/fitness.sh" </dev/null ) >"${CACHE_FITNESS}" 2>&1
  return $?
}

task_fmt     & PID_FMT=$!
task_clippy  & PID_CLIPPY=$!
task_test    & PID_TEST=$!
task_fitness & PID_FITNESS=$!

wait "${PID_FMT}";     RC_FMT=$?
wait "${PID_CLIPPY}";  RC_CLIPPY=$?
wait "${PID_TEST}";    RC_TEST=$?
wait "${PID_FITNESS}"; RC_FITNESS=$?

emit_section() {
  local title="$1" rc="$2" log="$3"
  if [ "${rc}" -eq 0 ]; then
    printf '✓ %s\n' "${title}" >&2
  else
    printf '✗ %s (rc=%s)\n' "${title}" "${rc}" >&2
    if [ -s "${log}" ]; then
      tail -n 40 "${log}" >&2
      printf '   (full log: %s)\n' "$(to_relpath "${log}")" >&2
    fi
  fi
}

emit_section "fmt"     "${RC_FMT}"     "${CACHE_FMT}"
emit_section "clippy"  "${RC_CLIPPY}"  "${CACHE_CLIPPY}"
emit_section "test"    "${RC_TEST}"    "${CACHE_TEST}"
emit_section "fitness" "${RC_FITNESS}" "${CACHE_FITNESS}"

# Persist verify state (epoch seconds + per-check rc) for the commit guard.
NOW="$(date +%s)"
cat >"${VERIFY_STATE_FILE}" <<EOF
{
  "timestamp": ${NOW},
  "fmt": ${RC_FMT},
  "clippy": ${RC_CLIPPY},
  "test": ${RC_TEST},
  "fitness": ${RC_FITNESS}
}
EOF

# TDD policy: test failure is informational. Block only on fmt / clippy / fitness violations.
BLOCK=0
[ "${RC_FMT}"     -ne 0 ] && BLOCK=1
[ "${RC_CLIPPY}"  -ne 0 ] && BLOCK=1
[ "${RC_FITNESS}" -eq 2 ] && BLOCK=1

if [ "${RC_TEST}" -ne 0 ]; then
  log_warn "tests failed — treating as TDD Red (warning only). Resolve before commit."
fi

if [ "${BLOCK}" -eq 1 ]; then
  log_block "Stop hook gating: fmt / clippy / fitness must pass. See logs above."
  exit 2
fi

exit 0
