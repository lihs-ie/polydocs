#!/usr/bin/env bash
# PostToolUse(Edit|Write|MultiEdit) — lightweight, path-dispatched checks.
# Exit codes: 0 always (warnings only at this stage).

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"
# shellcheck disable=SC1091
. "${LIB_DIR}/fitness.sh"

FILE_PATH="$(json_get '.tool_input.file_path')"
[ -n "${FILE_PATH}" ] || exit 0

REL="$(to_relpath "${FILE_PATH}")"

case "${REL}" in
  *.rs)
    if [ "$(have cargo)" = "1" ] && workspace_ready; then
      ( cd "${REPO_ROOT}" && cargo fmt --check --quiet -- "${FILE_PATH}" ) 2>&1 \
        | (grep -v '^$' || true) >&2 || log_warn "cargo fmt suggests changes in ${REL}"
    fi
    ;;
  */Cargo.toml|Cargo.toml)
    fitness_dip_direction || true
    fitness_adr002_deps_allowlist || true
    fitness_sqlite_vec_pin || true
    ;;
  Taskfile.pkl|*.pkl)
    if [ "$(have pkf)" = "1" ]; then
      ( cd "${REPO_ROOT}" && pkf check "${FILE_PATH}" ) >&2 2>&1 || log_warn "pkf check reported issues in ${REL}"
    fi
    ;;
  *)
    : ;;
esac

exit 0
