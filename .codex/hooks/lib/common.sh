#!/usr/bin/env bash
# Common helpers for polydocs Claude Code hooks.
# Sourced (not executed) by individual hook scripts.

set -uo pipefail

# Resolve repo root: this file lives at <repo>/.claude/hooks/lib/common.sh.
LIB_DIR_SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HOOKS_DIR="$(cd "${LIB_DIR_SELF}/.." && pwd)"
CLAUDE_DIR="$(cd "${HOOKS_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${CLAUDE_DIR}/.." && pwd)"
HOOKS_CACHE_DIR="${CLAUDE_DIR}/.hooks-cache"
VERIFY_STATE_FILE="${CLAUDE_DIR}/.verify-state.json"

mkdir -p "${HOOKS_CACHE_DIR}"

# Read the hook's stdin payload exactly once at source time.
# Hook entry scripts must export HOOK_READ_STDIN=1 before sourcing this file;
# standalone callers (tests, Taskfile invocations) leave it unset and skip the read.
if [ "${HOOK_READ_STDIN:-0}" = "1" ] && [ ! -t 0 ]; then
  HOOK_STDIN_RAW="$(cat 2>/dev/null || true)"
else
  HOOK_STDIN_RAW=""
fi

# json_get <jq-filter> — returns "" when jq missing or key absent.
json_get() {
  local filter="$1"
  [ -n "${HOOK_STDIN_RAW}" ] || { echo ""; return 0; }
  if ! command -v jq >/dev/null 2>&1; then
    echo ""
    return 0
  fi
  printf '%s' "${HOOK_STDIN_RAW}" | jq -r "${filter} // empty" 2>/dev/null || echo ""
}

log_warn() {
  printf '[polydocs-hook] %s\n' "$*" >&2
}

log_block() {
  printf '[polydocs-hook BLOCK] %s\n' "$*" >&2
}

# True when at least one polydocs-* crate exists; Cargo workspace is wired up.
workspace_ready() {
  [ -d "${REPO_ROOT}/crates/polydocs-domain" ]
}

# Best-effort tool check. echo 1 when present, 0 when missing.
have() {
  command -v "$1" >/dev/null 2>&1 && echo 1 || echo 0
}

# Convert an absolute path to a path relative to REPO_ROOT (no-op when outside).
to_relpath() {
  local p="$1"
  case "${p}" in
    "${REPO_ROOT}/"*) echo "${p#"${REPO_ROOT}/"}" ;;
    "${REPO_ROOT}")   echo "." ;;
    *)                echo "${p}" ;;
  esac
}
