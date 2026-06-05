#!/usr/bin/env bash
# PreToolUse(Write|Edit|MultiEdit) — block obvious secret writes.
# Exit codes: 0 allow / 2 block.

set -uo pipefail

export HOOK_READ_STDIN=1
LIB_DIR="$(cd "$(dirname "$0")/lib" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"

FILE_PATH="$(json_get '.tool_input.file_path')"
TOOL_NAME="$(json_get '.tool_name')"

# Reject ALL writes targeting dotenv files; users should hand-edit those.
if [ -n "${FILE_PATH}" ]; then
  REL="$(to_relpath "${FILE_PATH}")"
  case "${REL}" in
    *.env|*.env.*|*/.env|*/.env.*|.env|.env.*)
      log_block "Writing to dotenv files via Claude is disabled. Edit ${REL} manually."
      exit 2 ;;
    *id_rsa|*id_ed25519|*.pem|*.p12|*.pfx)
      log_block "Writing to private key file ${REL} is disabled."
      exit 2 ;;
  esac
fi

# Gather content payload depending on tool variant.
CONTENT=""
case "${TOOL_NAME}" in
  Write)
    CONTENT="$(json_get '.tool_input.content')" ;;
  Edit)
    CONTENT="$(json_get '.tool_input.new_string')" ;;
  MultiEdit)
    CONTENT="$(json_get '[.tool_input.edits[].new_string] | join("\n")')" ;;
  NotebookEdit)
    CONTENT="$(json_get '.tool_input.new_source')" ;;
esac

[ -n "${CONTENT}" ] || exit 0

# Pattern set: vendor-issued token prefixes + private key markers + AWS keys.
# Kept conservative to reduce false positives during prose / sample writes.
PATTERNS=(
  'ghp_[A-Za-z0-9]{36,}'
  'gho_[A-Za-z0-9]{36,}'
  'ghu_[A-Za-z0-9]{36,}'
  'ghs_[A-Za-z0-9]{36,}'
  'ghr_[A-Za-z0-9]{36,}'
  'github_pat_[A-Za-z0-9_]{82,}'
  'sk-[A-Za-z0-9]{32,}'
  'sk-ant-[A-Za-z0-9_-]{40,}'
  'xai-[A-Za-z0-9]{40,}'
  'AKIA[0-9A-Z]{16}'
  'ASIA[0-9A-Z]{16}'
  '-----BEGIN [A-Z ]*PRIVATE KEY-----'
  'AIza[0-9A-Za-z_-]{35}'
  'glpat-[A-Za-z0-9_-]{20,}'
)

HITS=""
for pat in "${PATTERNS[@]}"; do
  if printf '%s' "${CONTENT}" | grep -qE -e "${pat}"; then
    HITS="${HITS} ${pat}"
  fi
done

if [ -n "${HITS}" ]; then
  log_block "Possible secret detected in write payload (patterns:${HITS} ). Aborting."
  log_block "If this is a fixture / sample, use a placeholder like REPLACE_ME or sanitize before writing."
  exit 2
fi

exit 0
