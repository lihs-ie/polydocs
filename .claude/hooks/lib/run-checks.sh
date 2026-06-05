#!/usr/bin/env bash
# Run fmt / clippy / test / fitness, write .verify-state.json, and exit with
# the combined gate result (0 = pass, 1 = fmt/clippy/fitness failed).
# TDD Red (test failure only) exits 0 with a warning so WIP commits are allowed.
#
# Called from:
#   stop-check.sh  — Stop hook (output redirected to stderr for Claude Code display)
#   Taskfile.pkl   — pkf run check:all (output goes to stdout)

set -uo pipefail

LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# HOOK_READ_STDIN must be 0 when invoked from Taskfile; Stop hook sets it before sourcing.
export HOOK_READ_STDIN="${HOOK_READ_STDIN:-0}"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"
# shellcheck disable=SC1091
. "${LIB_DIR}/fitness.sh"

CACHE_FMT="${HOOKS_CACHE_DIR}/last-fmt.log"
CACHE_CLIPPY="${HOOKS_CACHE_DIR}/last-clippy.log"
CACHE_TEST="${HOOKS_CACHE_DIR}/last-test.log"
CACHE_FITNESS="${HOOKS_CACHE_DIR}/last-fitness.log"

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
  ( HOOK_READ_STDIN=0 run_with_timeout 90 bash -c '. "$0"; run_all_fitness' "${LIB_DIR}/fitness.sh" </dev/null ) >"${CACHE_FITNESS}" 2>&1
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
    printf '✓ %s\n' "${title}"
  else
    printf '✗ %s (rc=%s)\n' "${title}" "${rc}"
    if [ -s "${log}" ]; then
      tail -n 40 "${log}"
      printf '   (full log: %s)\n' "$(to_relpath "${log}")"
    fi
  fi
}

emit_section "fmt"     "${RC_FMT}"     "${CACHE_FMT}"
emit_section "clippy"  "${RC_CLIPPY}"  "${CACHE_CLIPPY}"
emit_section "test"    "${RC_TEST}"    "${CACHE_TEST}"
emit_section "fitness" "${RC_FITNESS}" "${CACHE_FITNESS}"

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

BLOCK=0
[ "${RC_FMT}"    -ne 0 ] && BLOCK=1
[ "${RC_CLIPPY}" -ne 0 ] && BLOCK=1
[ "${RC_FITNESS}" -eq 2 ] && BLOCK=1

if [ "${RC_TEST}" -ne 0 ]; then
  printf '[polydocs-hook] tests failed — TDD Red (warning only). Resolve before merging.\n'
fi

exit "${BLOCK}"
