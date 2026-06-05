#!/usr/bin/env bash
# Stop hook — delegates to run-checks.sh, then maps exit codes to Claude Code conventions.
# 0 = continue, 2 = block (fmt / clippy / fitness failed).

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"

STOP_HOOK_ACTIVE="$(json_get '.stop_hook_active')"
if [ "${STOP_HOOK_ACTIVE}" = "true" ]; then
  exit 0
fi

# run-checks.sh writes to stdout; redirect to stderr so Claude Code shows the output.
bash "${LIB_DIR}/run-checks.sh" >&2
RC=$?

if [ "${RC}" -ne 0 ]; then
  log_block "Stop hook gating: fmt / clippy / fitness must pass. See logs above."
  exit 2
fi

exit 0
