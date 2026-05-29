#!/usr/bin/env bash
# Architecture fitness functions for polydocs.
# Each function prints findings to stderr and returns:
#   0  — clean
#   1  — warning (caller may surface but not block)
#   2  — violation (caller should block)
# When the workspace is not yet bootstrapped, functions skip with status 0.

set -uo pipefail

# shellcheck source=common.sh
LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck disable=SC1091
. "${LIB_DIR}/common.sh"

DOMAIN_SRC="${REPO_ROOT}/crates/polydocs-domain/src"
DOMAIN_TOML="${REPO_ROOT}/crates/polydocs-domain/Cargo.toml"
WORKSPACE_TOML="${REPO_ROOT}/Cargo.toml"

# 1a. DIP: polydocs-domain must not depend on any other polydocs-* crate.
fitness_dip_direction() {
  [ -f "${DOMAIN_TOML}" ] || return 0
  local hits
  hits="$(grep -nE '^[[:space:]]*polydocs-' "${DOMAIN_TOML}" || true)"
  if [ -n "${hits}" ]; then
    log_block "ADR-001 violation: polydocs-domain/Cargo.toml depends on polydocs-* crate:"
    printf '%s\n' "${hits}" >&2
    return 2
  fi
  return 0
}

# 1b. ADR-001 layered direction:
#   polydocs-use-case        ⇒ polydocs-domain only
#   polydocs-infrastructure  ⇒ polydocs-domain only
#   polydocs-presentation    ⇒ polydocs-domain / -use-case / -infrastructure
fitness_layer_directions() {
  local violations=""
  _layer_scan() {
    local crate="$1"; shift
    local toml="${REPO_ROOT}/crates/${crate}/Cargo.toml"
    [ -f "${toml}" ] || return 0
    local allow=" $* "
    local line dep
    while IFS= read -r line; do
      dep="$(printf '%s' "${line}" | sed -E 's/^[[:space:]]*([A-Za-z0-9_-]+)[[:space:]]*=.*$/\1/')"
      [ -n "${dep}" ] || continue
      case "${allow}" in
        *" ${dep} "*) continue ;;
      esac
      violations="${violations}${crate} depends on disallowed crate: ${dep}\n"
    done < <(grep -E '^[[:space:]]*polydocs-' "${toml}" || true)
  }
  _layer_scan polydocs-use-case       polydocs-domain
  _layer_scan polydocs-infrastructure polydocs-domain
  _layer_scan polydocs-presentation   polydocs-domain polydocs-use-case polydocs-infrastructure
  if [ -n "${violations}" ]; then
    log_block "ADR-001 layered direction violation:"
    printf '%b' "${violations}" >&2
    return 2
  fi
  return 0
}

# 2a. ADR-002 §1: Domain must not call IO / subprocess / external clients.
fitness_adr002_io_ban() {
  [ -d "${DOMAIN_SRC}" ] || return 0
  local pattern
  pattern='use[[:space:]]+std::fs|use[[:space:]]+std::net|use[[:space:]]+std::process|use[[:space:]]+tokio::fs|use[[:space:]]+tokio::net|use[[:space:]]+tokio::process|use[[:space:]]+rusqlite|use[[:space:]]+reqwest|use[[:space:]]+hyper|use[[:space:]]+git2|use[[:space:]]+candle|Command::new'
  local hits
  hits="$(grep -rnE "${pattern}" "${DOMAIN_SRC}" || true)"
  if [ -n "${hits}" ]; then
    log_block "ADR-002 §1 violation: external IO inside polydocs-domain:"
    printf '%s\n' "${hits}" >&2
    return 2
  fi
  return 0
}

# 2b. ADR-002 §2: Domain Cargo.toml [dependencies] must stay within an allow-list.
fitness_adr002_deps_allowlist() {
  [ -f "${DOMAIN_TOML}" ] || return 0
  # Allow-list per ADR-002 §2 plus async-trait/tokio (used by trait signatures).
  local allow_re
  allow_re='^(serde|serde_json|thiserror|rayon|tokio|async-trait|url|chrono)$'
  local bad="" line dep
  local in_deps=0
  while IFS= read -r line; do
    case "${line}" in
      "[dependencies]"|"[dev-dependencies]"|"[build-dependencies]") in_deps=1; continue ;;
      "["*"]") in_deps=0; continue ;;
    esac
    [ "${in_deps}" = "1" ] || continue
    case "${line}" in
      ""|"#"*) continue ;;
    esac
    dep="$(printf '%s' "${line}" | sed -E 's/^[[:space:]]*([A-Za-z0-9_-]+)[[:space:]]*=.*$/\1/')"
    [ -n "${dep}" ] || continue
    [ "${dep}" = "${line}" ] && continue
    if [ "${dep}" = "mockall" ] && printf '%s' "${line}" | grep -q 'optional[[:space:]]*=[[:space:]]*true'; then
      continue
    fi
    if [ "${dep}" = "proptest" ]; then
      continue
    fi
    if ! [[ "${dep}" =~ ${allow_re} ]]; then
      bad="${bad}${dep}\n"
    fi
  done < "${DOMAIN_TOML}"
  if [ -n "${bad}" ]; then
    log_block "ADR-002 §2 violation: polydocs-domain depends on out-of-allowlist crate(s):"
    printf '%b' "${bad}" >&2
    log_warn "Allow-list: serde/serde_json/thiserror/rayon/tokio/async-trait/url/chrono plus optional mockall and dev-only proptest"
    return 2
  fi
  return 0
}

# 2c. ADR-002 §3 (best-effort): warn on interior mutability / global state in Domain.
fitness_adr002_state_warn() {
  [ -d "${DOMAIN_SRC}" ] || return 0
  local pattern
  pattern='static[[:space:]]+mut|Mutex<|RwLock<|RefCell<|Cell<|OnceCell<|OnceLock<|lazy_static!|once_cell'
  local hits
  hits="$(grep -rnE "${pattern}" "${DOMAIN_SRC}" || true)"
  if [ -n "${hits}" ]; then
    log_warn "ADR-002 §3 warning: possible mutable/shared state in polydocs-domain (review manually):"
    printf '%s\n' "${hits}" >&2
    return 1
  fi
  return 0
}

# 2d. ADR-002 §4: Domain files capped at 200 lines.
fitness_adr002_loc_warn() {
  [ -d "${DOMAIN_SRC}" ] || return 0
  local big=""
  while IFS= read -r -d '' f; do
    local n
    n="$(wc -l < "${f}" | tr -d ' ')"
    if [ "${n}" -gt 200 ]; then
      big="${big}${n} $(to_relpath "${f}")\n"
    fi
  done < <(find "${DOMAIN_SRC}" -name '*.rs' -print0)
  if [ -n "${big}" ]; then
    log_warn "ADR-002 §4 warning: polydocs-domain file(s) exceed 200 lines:"
    printf '%b' "${big}" >&2
    return 1
  fi
  return 0
}

# 3. ADR-003: sqlite-vec must be pinned with a strict `="X.Y.Z"` form (no caret).
# Currently expects =0.1.9; ADR-003 originally specified =0.1.10-alpha.4 but that
# version is unbuildable due to an upstream packaging bug — ADR-003 needs an update.
# Crates that inherit via `sqlite-vec = { workspace = true }` are OK as long as
# the workspace root's [workspace.dependencies] pins it correctly.
fitness_sqlite_vec_pin() {
  local expected_pin='"=0.1.9"'
  while IFS= read -r -d '' f; do
    local line
    line="$(grep -nE '^[[:space:]]*sqlite-vec[[:space:]]*=' "${f}" || true)"
    [ -n "${line}" ] || continue
    if printf '%s' "${line}" | grep -qE 'workspace[[:space:]]*=[[:space:]]*true'; then
      continue
    fi
    if ! printf '%s' "${line}" | grep -qF "${expected_pin}"; then
      log_block "ADR-003 violation: sqlite-vec must be pinned to ${expected_pin} (no caret) in $(to_relpath "${f}"):"
      printf '%s\n' "${line}" >&2
      return 2
    fi
  done < <(find "${REPO_ROOT}" -path "${REPO_ROOT}/target" -prune -o -name 'Cargo.toml' -print0)
  return 0
}

# 4. Infrastructure mod cycle (best-effort via cargo modules).
fitness_infra_no_cycle() {
  workspace_ready || return 0
  [ "$(have cargo)" = "1" ] || return 0
  [ "$(have cargo-modules)" = "1" ] || return 0
  local out rc
  out="$(cd "${REPO_ROOT}" && cargo modules dependencies --package polydocs-infrastructure --no-externs --no-fns --no-traits --no-types --no-uses 2>&1)"
  rc=$?
  if [ "${rc}" -ne 0 ]; then
    log_warn "cargo modules failed (rc=${rc}); skipping mod-cycle check"
    return 1
  fi
  if printf '%s' "${out}" | grep -qiE 'cycle|circular'; then
    log_block "Infrastructure mod cycle detected:"
    printf '%s\n' "${out}" >&2
    return 2
  fi
  return 0
}

# 5. Workspace dependency direction via cargo deny.
fitness_cargo_deny() {
  workspace_ready || return 0
  [ "$(have cargo)" = "1" ] || return 0
  [ -f "${REPO_ROOT}/deny.toml" ] || return 0
  [ "$(have cargo-deny)" = "1" ] || { log_warn "cargo-deny not installed; skipping"; return 1; }
  local out rc
  out="$(cd "${REPO_ROOT}" && cargo deny check bans 2>&1)"
  rc=$?
  if [ "${rc}" -ne 0 ]; then
    log_block "cargo deny check bans failed:"
    printf '%s\n' "${out}" >&2
    return 2
  fi
  return 0
}

# Aggregate runner. Honors POLYDOCS_FITNESS_MODE = warn|block (default block).
run_all_fitness() {
  local mode="${POLYDOCS_FITNESS_MODE:-block}"
  local agg=0 rc=0
  for fn in \
    fitness_dip_direction \
    fitness_layer_directions \
    fitness_adr002_io_ban \
    fitness_adr002_deps_allowlist \
    fitness_adr002_state_warn \
    fitness_adr002_loc_warn \
    fitness_sqlite_vec_pin \
    fitness_infra_no_cycle \
    fitness_cargo_deny
  do
    "${fn}"
    rc=$?
    if [ "${rc}" -gt "${agg}" ]; then
      agg="${rc}"
    fi
  done
  if [ "${mode}" = "warn" ] && [ "${agg}" = "2" ]; then
    agg=1
  fi
  return "${agg}"
}
