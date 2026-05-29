#!/usr/bin/env bash
# PostToolUse(Edit|Write) for docs/11-adr/* — warn when CLAUDE.md may need updating.
# Exit codes: 0 always (advisory only).

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"

FILE_PATH="$(json_get '.tool_input.file_path')"
[ -n "${FILE_PATH}" ] || exit 0

REL="$(to_relpath "${FILE_PATH}")"
case "${REL}" in
  docs/11-adr/*.md) : ;;
  *) exit 0 ;;
esac

# Skip pure typo / metadata edits: trigger when "## 決定" or "## Decision" section is present.
if ! grep -qE '^##[[:space:]]+(決定|Decision)' "${FILE_PATH}" 2>/dev/null; then
  exit 0
fi

ADR_BASENAME="$(basename "${REL}")"
ADR_NUM="$(printf '%s' "${ADR_BASENAME}" | sed -E 's/^0*([0-9]+).*/\1/')"
ADR_REFS=("${ADR_BASENAME%.md}" "ADR-${ADR_NUM}" "ADR-$(printf '%03d' "${ADR_NUM:-0}")")

referenced_in() {
  local file="$1" ref
  [ -f "${file}" ] || return 1
  for ref in "${ADR_REFS[@]}"; do
    [ -z "${ref}" ] && continue
    if grep -qF -- "${ref}" "${file}" 2>/dev/null; then
      return 0
    fi
  done
  return 1
}

if referenced_in "${REPO_ROOT}/CLAUDE.md"; then
  exit 0
fi
if referenced_in "${REPO_ROOT}/docs/11-adr/README.md"; then
  exit 0
fi

log_warn "ADR ${ADR_BASENAME} edited but neither CLAUDE.md nor docs/11-adr/README.md references it."
log_warn "Consider syncing the architecture/compliance section so downstream agents pick up the change."
exit 0
