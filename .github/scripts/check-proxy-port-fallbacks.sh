#!/usr/bin/env bash
# Guard the local-proxy ports against silent drift (#434, #435).
#
# Each proxy's port is defined once, in the let block of
# home/common/default.nix, and flows to the systemd service environment
# and the shell session variables. Two places keep a literal copy BY
# DESIGN, as the documented fallback for launches that never see those
# variables:
#
#   - bin/<name>-proxy.mjs: parseProxyPort('<VAR>', <port>) (or the older
#     process.env.<VAR> || '<port>' form)
#   - .opencode/opencode.jsonc: {env:<VAR>:-<port>} in the provider
#     baseURL (opencode's {env:VAR} substitution has no fallback of its
#     own; the :- form is what keeps a non-shell launch — systemd
#     service, desktop, VS Code — from resolving to an empty port).
#
# This script fails, naming the offender, when any copy disagrees with
# the let-block definition, when a baseURL loses its :- fallback, or
# when a bare {env:<VAR>} or a literal proxy port reappears in
# opencode.jsonc. The route proxy has no baseURL in this repo.
#
# Retired 2026-10-30 (bce524fc): agy-proxy (:18743) and
# antigravity-ls-proxy (:18745) — their lets and units were removed and
# antigravity-direct (:18751, below) is the single Antigravity door.
# Retired 2026-11-04 (opencode#1414): the antigravity-direct door itself
# is gone — let, unit, session var, bin program and this row removed in
# one change; the provider id lives on over the in-fork native provider.
# Their bin/ scripts remained in the repo as history until the
# 2026-11-06 proxy-infra decommission removed them; their disabled
# opencode.jsonc providers keep the old fallbacks; see
# the retirement note in home/common/default.nix. They are deliberately
# NOT rows here — restoring one means restoring its let from git
# history and re-adding its row in the same change (#2961).
#
# Retired 2026-11-04 (opencode#1410): the clef door (:18742) is gone
# the same way — let, unit + socket, session var, bin program and
# this row removed in one change; the OpenChamber classifier rides
# the in-fork facade's /v1/systemone on the opencode server
# (127.0.0.1:13420), proven byte-identical to the door on the
# recorded classifier probe before the repoint.
#
# Retired 2026-11-04 (opencode#1153): the route proxy (:18750) is
# gone the same way — let, unit, bin program and this row removed
# in one change; its only live consumer (OpenClaw) rides the
# server facade at 127.0.0.1:13420/v1.
#
# Retired 2026-11-03 (#5240): the design-code door (:18746) was removed
# outright (7b51087cc removed its let and unit; a0755459e removed its
# opencode.jsonc door shell), so its row is gone from the table below,
# same pattern as the 2026-10-30 retirements; bin/design-code-proxy.mjs
# remained as history until the 2026-11-06 proxy-infra decommission
# removed it. The codex door
# (:18744) was retired 2026-11-06 (Drew, proxy-infra
# decommission) the same way -- let, units, session var, bin
# program, launcher and its row below removed in one change.
# The fork's native openai provider replaced the bridge: its
# opencode.jsonc providers were deleted 2026-11-03 (1dad07b4a
# re-seated the openai-codex routes onto openai-plan) and the
# door's credential sync was re-homed into the fork
# (opencode#1468), leaving the door with no consumers.
#
# Retired 2026-11-06 (Drew, proxy-infra decommission): the
# commandcode door (:18748) and the claude-code door (:18749) are
# gone the same way — let, unit, session var, bin program and their
# rows below removed in one change. Both providers were repointed
# to the fork's native wire-emulation providers on 2026-11-05
# (code#6117, opencode#1749); this guard had been failing on their
# stale rows since that repoint removed the jsonc baseURLs.
#
# Retired 2026-11-06 (Drew, muse-direct order): the muse door
# (:18747), this guard's last row, is gone the same way — the
# provider went native in the fork (@opencode/ai/providers/
# muse-direct, opencode#1825). The row list is empty and the guard
# passes vacuously; it stays wired so a future proxy door re-adds
# its row here on purpose.
set -euo pipefail

# Usage: check-proxy-port-fallbacks.sh (no arguments). Anything else is
# a usage error before any file read (operator-script argument
# contract, #3352).
usage() {
  printf 'usage: %q\n' "$(basename "$0")" >&2
}

if [[ $# -ne 0 ]]; then
  printf '%q: unexpected argument: %q\n' "$(basename "$0")" "$1" >&2
  usage
  exit 2
fi

# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  printf 'check-proxy-port-fallbacks: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
repo_root="$(cd "$(dirname "$script_path")/../.." && pwd)"
nix_file="$repo_root/home/common/default.nix"
config_file="$repo_root/.opencode/opencode.jsonc"

# var | let binding | proxy script | has an opencode.jsonc baseURL
proxies=(
)

# The guard certifies agreement between these files; if either is
# missing or misshapen (directory, FIFO, unreadable shape) there is
# nothing to certify and grep's exit 2 must not read as "no match"
# (#23690).
for guarded in "$nix_file" "$config_file"; do
  if [[ ! -f $guarded ]]; then
    printf '::error::guarded file is missing or not a regular file: %q\n' "$guarded"
    exit 1
  fi
done

failed=0
for entry in "${proxies[@]}"; do
  IFS='|' read -r var let_name script has_config <<<"$entry"

  if [[ ! -f $repo_root/$script ]]; then
    echo "::error::$script is missing or not a regular file."
    failed=1
    continue
  fi

  let_port="$(grep -E "^[[:space:]]*${let_name} = [0-9]+;" "$nix_file" | grep -oE '[0-9]+' | head -1 || true)"
  if [[ -z $let_port ]]; then
    echo "::error::${let_name} definition not found in home/common/default.nix."
    failed=1
    continue
  fi

  if ! grep -qF "parseProxyPort('${var}', ${let_port})" "$repo_root/$script" &&
    ! grep -qF "parseProxyPort(\"${var}\", ${let_port})" "$repo_root/$script" &&
    ! grep -qF "process.env.${var} || '${let_port}'" "$repo_root/$script" &&
    ! grep -qF "process.env.${var} || ${let_port}" "$repo_root/$script"; then
    echo "::error::$script fallback for ${var} does not match the ${let_name} definition (${let_port}) in home/common/default.nix."
    failed=1
  fi

  if [[ $has_config == yes ]] && ! grep -qF "{env:${var}:-${let_port}}" "$config_file"; then
    echo "::error::.opencode/opencode.jsonc has no {env:${var}:-${let_port}} baseURL — the fallback must match the ${let_name} definition (${let_port}); a bare {env:${var}} resolves to an empty port outside a home-manager shell (#434)."
    failed=1
  fi
  if grep -qF "{env:${var}}" "$config_file"; then
    echo "::error::.opencode/opencode.jsonc uses a bare {env:${var}} with no :- fallback (#434)."
    failed=1
  fi
done

# The same hardcoded port in localhost or IPv6-loopback spelling drifts
# just as silently; a longer port that merely starts with a guarded one
# (187440) is a different port and must not match. Equivalent spellings
# count too (#23826): DNS names are case-insensitive (LOCALHOST), the
# trailing-dot FQDN form (localhost.) resolves the same, and resolvers
# accept zero-padded 127 octets (127.000.0.1). URL parsers also
# normalize hex/decimal/octal/short/trailing-dot IPv4 (0x7f000001,
# 2130706433, 0177.0.0.1, 127.1, 127.0.0.1.), expanded and IPv4-mapped
# IPv6 loopback ([0:0:0:0:0:0:0:1], [::ffff:127.0.0.1]), and a
# leading-zero port (018744) to the same literal (#23980).
literal_status=0
grep -qiE '(^|[^0-9a-z._-])((127(\.0*[0-9]{1,3}){3}\.?|127(\.0*[0-9]{1,3}){1,2}|0+177(\.0*[0-9]{1,3}){1,3}\.?|0x0*7f000001|0x0*7f(\.(0x[0-9a-f]+|0*[0-9]{1,3})){1,3}|2130706433|localhost\.?|\[(::0*1|0{1,4}::0*1|0{1,4}(:0{1,4})+:0*1|::ffff:(127(\.0*[0-9]{1,3}){3}|7f00:0*1)|0{1,4}(:0{1,4}){4}:ffff:(127(\.0*[0-9]{1,3}){3}|7f00:0*1))\])):0*187(4[0-9]|5[01])([^0-9]|$)' "$config_file" || literal_status=$?
if [[ $literal_status -eq 0 ]]; then
  echo "::error::.opencode/opencode.jsonc hardcodes a literal proxy port — use {env:<VAR>:-<port>} so the copies cannot drift (#435)."
  failed=1
elif [[ $literal_status -ne 1 ]]; then
  echo "::error::could not scan .opencode/opencode.jsonc for literal proxy ports (grep exit $literal_status)."
  failed=1
fi

if [[ $failed -ne 0 ]]; then
  exit 1
fi

echo "proxy port fallbacks match the home/common/default.nix definitions (${#proxies[@]} proxies)."

# Retirement gate (#5610): a proxy or provider door may only be retired
# when no configuration still names it. The port guard above proves fallback
# copies agree; this gate verifies that when a provider is retired, no active
# configuration references remain in the tracked or deployed config.
# Run explicitly during decommissioning:
#   scripts/check-provider-retirement-gate.sh <provider-id>
# For example, before removing a proxy door/unit:
#   scripts/check-provider-retirement-gate.sh opencode-route
