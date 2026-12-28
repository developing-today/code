#!/usr/bin/env bash
# Byte-parity drift guard for the fleet-search / atlas-search writers
# (#5920, contract origin #5433) and the Atlas service (server.rs,
# rehomed as `fleet serve search` in #5604).
#
# pkgs/fleet/crates/fleet-search/src/{pyjson,render}.rs are verbatim
# copies of pkgs/atlas-search/crates/atlas-search/src/{pyjson,render}.rs
# (fleet step 5, #5433): the output-parity contract lives in these
# writers, so the fleet verb renders service envelopes byte-identically
# to atlas-search. Nothing enforced that after the port, so a fix to a
# float-formatting or escaping edge case in one copy would silently
# break the contract.
#
# server.rs is held the same way: the service must behave identically
# whether it runs as `atlas-search serve` or `fleet serve search`. The
# only intentional body difference is the binary name in the HOME error
# (#5640); the guard pins and normalizes exactly that diagnostic.
#
# Rule: after removing each file's parity header -- the four `//!`
# lines at lines 2-5, directly after the shared first line -- the two
# copies of each pair must be byte-identical. The headers are not
# free-form: this script pins their exact text, so a header that
# changes or disappears fails here too, and an intentional header
# change must update this script in the same PR. Any other divergence
# fails with a diff.
#
# Usage: check-fleet-search-parity.sh [REPO_ROOT]
# REPO_ROOT defaults to the tree two directories above this script.
set -euo pipefail

# Argument contract (#3352): the whole command line is the single
# optional positional argument below; anything else is a usage
# error (exit 2) before any file is read. An explicitly empty or
# option-like REPO_ROOT is unaccounted for, not a request for the
# default root: silently substituting the script's own tree would
# certify a tree the caller never named.
usage_error() {
  echo "Usage: check-fleet-search-parity.sh [REPO_ROOT]" >&2
  exit 2
}

[[ $# -le 1 ]] || usage_error
if [[ $# -eq 1 && (-z $1 || $1 == -*) ]]; then
  usage_error
fi

# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [[ $# -eq 1 ]]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [[ -z $script_path ]]; then
    printf 'check-fleet-search-parity: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi
if [ ! -d "$ROOT" ]; then
  printf 'check-fleet-search-parity: REPO_ROOT is not a directory: %q\n' "$ROOT" >&2
  exit 2
fi

ATLAS_DIR="$ROOT/pkgs/atlas-search/crates/atlas-search/src"
FLEET_DIR="$ROOT/pkgs/fleet/crates/fleet-search/src"

ATLAS_HEADER_WRITERS='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate,
//! ported in fleet step 5 (#5433): the output-parity contract lives
//! in these writers, so mirror every change there. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh (#5920).'

FLEET_HEADER_WRITERS='//! Ported verbatim from pkgs/atlas-search'\''s bin crate in fleet step 5
//! (#5433): the output-parity contract lives in these writers, so the
//! fleet verb renders service envelopes byte-identically to atlas-search.
//! Drift guard: .github/scripts/check-fleet-search-parity.sh (#5920).'

ATLAS_HEADER_SERVER='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate,
//! rehomed in #5604 (`fleet serve search`): the Atlas service must
//! behave identically under either name, so mirror every change
//! there. Drift guard: .github/scripts/check-fleet-search-parity.sh.'

FLEET_HEADER_SERVER='//! Rehomed verbatim from pkgs/atlas-search'\''s bin crate in #5604
//! (`fleet serve search`): the Atlas service must behave identically
//! under either name, so mirror every change in both copies.
//! Drift guard: .github/scripts/check-fleet-search-parity.sh.'

ATLAS_HEADER_FEEDBACK='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate,
//! split from server.rs in #10446 to satisfy the production-line
//! limit: mirror every change there. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

FLEET_HEADER_FEEDBACK='//! Rehomed verbatim copy of pkgs/atlas-search'\''s server_feedback.rs,
//! split from server.rs in #10446 to satisfy the production-line
//! limit: mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

ATLAS_HEADER_HTTP='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate,
//! split from server.rs in #12671 to satisfy the production-line
//! limit: mirror every change there. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

FLEET_HEADER_HTTP='//! Rehomed verbatim copy of pkgs/atlas-search'\''s server_http.rs,
//! split from server.rs in #12671 to satisfy the production-line
//! limit: mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'
# server/server_error.rs is a verbatim pair too (#16255 slice 5 split
# it out of server.rs in the atlas copy only, which silently broke
# this guard until #15653): the two copies are fully identical,
# header included, so both pins below are the same text.
ATLAS_HEADER_ERROR='//!
//! Split from [`super`] (#16255) to keep `server` under the
//! production line limit.'

FLEET_HEADER_ERROR='//!
//! Split from [`super`] (#16255) to keep `server` under the
//! production line limit.'

ATLAS_HEADER_CONFIG='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate,
//! split from server.rs in #16255 to satisfy the production-line
//! limit: mirror every change there. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

FLEET_HEADER_CONFIG='//! Rehomed verbatim copy of pkgs/atlas-search'\''s server_config.rs,
//! split from server.rs in #16255 to satisfy the production-line
//! limit: mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

ATLAS_HEADER_WS='//! Source of the verbatim copy in pkgs/fleet'\''s fleet-search crate:
//! mirror every change there. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.
//!'

FLEET_HEADER_WS='//! Rehomed verbatim copy of pkgs/atlas-search'\''s server_ws.rs (#34352):
//! the streaming door must behave identically under either name, so
//! mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.'

# Guard the mktemp result before use (#24127): an empty result
# would turn every "$TMP/..." path into a root-relative write.
TMP="$(mktemp -d)" || TMP=""
if [[ -z $TMP || ! -d $TMP ]]; then
  echo "check-fleet-search-parity: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$TMP"' EXIT

fail=0

normalize_server_home_error() { # <file> <binary-name>
  local file="$1" binary="$2"
  local expected="HOME is not set or is empty: $binary requires a non-empty HOME to resolve its state/config paths (issue #5640)"
  local normalized="HOME is not set or is empty: search service requires a non-empty HOME to resolve its state/config paths (issue #5640)"
  local count
  # -o counts every occurrence, including two occurrences on one line.
  count="$(grep -F -o "$expected" "$file" | wc -l || true)"
  count="${count//[[:space:]]/}"
  if [ "$count" != "1" ]; then
    printf '::error::check-fleet-search-parity: expected exactly one #5640 HOME diagnostic for %q in %q (found %q)\n' "$binary" "$file" "$count"
    return 1
  fi
  sed -i "s|$expected|$normalized|" "$file"
}

# check_pair <name> <atlas-header> <fleet-header> : compare
# $ATLAS_DIR/<name> with $FLEET_DIR/<name>.
check_pair() {
  local name="$1" ATLAS_HEADER="$2" FLEET_HEADER="$3"
  local atlas="$ATLAS_DIR/$name" fleet="$FLEET_DIR/$name"
  local f
  for f in "$atlas" "$fleet"; do
    if [ ! -f "$f" ]; then
      printf '::error::check-fleet-search-parity: missing file: %q (#5920)\n' "$f"
      fail=1
      return
    fi
  done

  # The parity header is lines 2-5 of each copy; pin its exact text.
  local got_atlas got_fleet
  got_atlas="$(sed -n '2,5p' "$atlas")"
  got_fleet="$(sed -n '2,5p' "$fleet")"
  if [ "$got_atlas" != "$ATLAS_HEADER" ]; then
    printf '::error::check-fleet-search-parity: parity header changed or missing in %q -- the header is pinned by this guard; update the header and this script together (#5920)\n' "$atlas"
    fail=1
  fi
  if [ "$got_fleet" != "$FLEET_HEADER" ]; then
    printf '::error::check-fleet-search-parity: parity header changed or missing in %q -- the header is pinned by this guard; update the header and this script together (#5920)\n' "$fleet"
    fail=1
  fi

  # Everything except the parity header (line 1 + lines 6+) must match.
  mkdir -p "$(dirname "$TMP/$name")"
  sed '2,5d' "$atlas" >"$TMP/$name.atlas"
  sed '2,5d' "$fleet" >"$TMP/$name.fleet"
  if [ "$name" = "server.rs" ]; then
    # #5640 intentionally names the binary in its HOME diagnostic. Pin
    # each exact variant above, then compare the rest of the service.
    normalize_server_home_error "$TMP/$name.atlas" atlas-search || return 1
    normalize_server_home_error "$TMP/$name.fleet" fleet-search || return 1
  fi
  if ! diff -u "$TMP/$name.atlas" "$TMP/$name.fleet" >"$TMP/$name.diff"; then
    echo "::error::check-fleet-search-parity: $name diverged between atlas-search and fleet-search beyond the parity header -- the #5433/#5604 byte-parity contract is broken; mirror the change in both copies (#5920)"
    cat "$TMP/$name.diff"
    fail=1
  fi
}

check_pair pyjson.rs "$ATLAS_HEADER_WRITERS" "$FLEET_HEADER_WRITERS"
check_pair render.rs "$ATLAS_HEADER_WRITERS" "$FLEET_HEADER_WRITERS"
check_pair server.rs "$ATLAS_HEADER_SERVER" "$FLEET_HEADER_SERVER"
check_pair server/server_feedback.rs "$ATLAS_HEADER_FEEDBACK" "$FLEET_HEADER_FEEDBACK"
check_pair server/server_http.rs "$ATLAS_HEADER_HTTP" "$FLEET_HEADER_HTTP"
check_pair server/server_error.rs "$ATLAS_HEADER_ERROR" "$FLEET_HEADER_ERROR"
check_pair server/server_config.rs "$ATLAS_HEADER_CONFIG" "$FLEET_HEADER_CONFIG"
check_pair server/server_ws.rs "$ATLAS_HEADER_WS" "$FLEET_HEADER_WS"

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "fleet-search parity: OK - pyjson.rs, render.rs, server.rs, server/server_feedback.rs, server/server_http.rs, server/server_error.rs, server/server_config.rs and server/server_ws.rs match atlas-search byte-for-byte outside the pinned parity headers (#5433 contract, guard #5920)"
