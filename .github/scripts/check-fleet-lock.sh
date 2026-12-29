#!/usr/bin/env bash
# Fleet Cargo.lock freshness guard (#10363).
#
# fleet-search path-depends on atlas-search crates (atlas-core,
# atlas-embed, atlas-proto) whose manifests live outside the fleet
# workspace. When one of them gains a dependency, pkgs/fleet/Cargo.lock
# silently falls behind: nothing in the fleet tree changed, and crane's
# own lockfile check compares the lock with the vendor dir built from
# that same lock, so a stale lock validates against itself. The first
# failure used to be a switch build dying at fleet-0.1.0.drv with
# "no matching package named ... found" (#8260, then #10362).
#
# This guard re-resolves the fleet workspace against the real manifests
# with `cargo metadata --locked`, which refuses to run when the
# committed lock is not the lock cargo would write. It compiles
# nothing, so it takes seconds.
#
# Usage: check-fleet-lock.sh [MANIFEST]
#   MANIFEST defaults to pkgs/fleet/Cargo.toml in this repo.
#   FLEET_LOCK_CARGO_FLAGS may carry --offline/--frozen only; any
#   other flag is a usage error, because flags such as --no-deps
#   would skip the resolution this guard exists to check (#23913).
set -euo pipefail

# Boundary (#23685): refuse extra/empty arguments instead of silently
# certifying the first or default manifest.
if [ "$#" -gt 1 ]; then
  echo "::error::fleet lock guard: expected at most one MANIFEST argument" >&2
  exit 2
fi
if [ "$#" -eq 1 ] && [ -z "$1" ]; then
  echo "::error::fleet lock guard: MANIFEST argument must not be empty" >&2
  exit 2
fi
# An option-like MANIFEST is a wrapper typo, not a path (#23800):
# reporting it as "manifest not found" masks it as a lock failure.
if [ "$#" -eq 1 ]; then
  case "$1" in
  -*)
    printf '::error::fleet lock guard: MANIFEST must be a path, got option-like argument: %q\n' "$1" >&2
    exit 2
    ;;
  esac
fi
# Symlink anchor (#24080): resolve the script file before anchoring
# the default MANIFEST, or a symlinked invocation certifies the
# decoy tree beside the symlink. An explicit MANIFEST is unchanged.
if [ "$#" -eq 1 ]; then
  MANIFEST="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [ -z "$script_path" ] || [ ! -f "$script_path" ]; then
    printf '::error::fleet lock guard: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
  MANIFEST="$ROOT/pkgs/fleet/Cargo.toml"
fi

# Flag seam (#23913): tokenize without glob expansion and allowlist
# only the flags that cannot weaken the locked resolution. Anything
# else (for example --no-deps, which certifies a stale lock, or a
# glob that expands to cwd filenames) is a usage error.
cargo_flags=()
flags_text="${FLEET_LOCK_CARGO_FLAGS:-}"
flags_text="${flags_text//$'\n'/ }"
flags_text="${flags_text//$'\r'/ }"
flags_text="${flags_text//$'\t'/ }"
if [ -n "${flags_text// /}" ]; then
  read -ra cargo_flags <<<"$flags_text"
  for flag in "${cargo_flags[@]}"; do
    case "$flag" in
    --offline | --frozen) ;;
    *)
      printf '::error::fleet lock guard: unsupported FLEET_LOCK_CARGO_FLAGS entry: %q (only --offline/--frozen)\n' "$flag" >&2
      exit 2
      ;;
    esac
  done
fi

if [ ! -f "$MANIFEST" ]; then
  printf '::error::fleet lock guard: manifest not found: %q\n' "$MANIFEST"
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "::error::fleet lock guard: cargo is not on PATH"
  exit 1
fi

if out=$(cargo metadata --locked --format-version 1 ${cargo_flags[@]+"${cargo_flags[@]}"} \
  --manifest-path "$MANIFEST" 2>&1 >/dev/null); then
  printf 'fleet lock guard: OK — %q/Cargo.lock matches the resolved workspace\n' "$(dirname "$MANIFEST")"
  exit 0
fi

echo "$out" | tail -20
if printf '%s' "$out" | grep -qE 'lock file .*needs to be updated|cannot update the lock file|--locked was passed'; then
  printf '::error::fleet lock guard: %q/Cargo.lock is stale against the manifests it resolves (often an atlas-search crate gained a dependency). Fix: cargo update --workspace --manifest-path %q, then commit the lock.\n' "$(dirname "$MANIFEST")" "$MANIFEST"
else
  printf '::error::fleet lock guard: cargo could not resolve %q (see the output above)\n' "$MANIFEST"
fi
exit 1
