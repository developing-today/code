#!/usr/bin/env bash
# Dependency-bump Nix gate (#14195).
#
# Dependency automation bumps lockfiles/manifests without regenerating the
# pinned Nix hashes that cover those trees (vendorHash, npmDepsHash, FOD),
# so the NixOS build breaks on main — four instances in one night
# (#14051, #14122, #14140, the openchamber standalone FOD hash) plus the
# Cargo-side variant (#14315: bump landed, adaptation did not).
#
# This gate enforces the companion-change rule: a change to a derivation's
# dependency inputs must ship alongside the pinned-hash refresh in the
# same diff. A bump that touches only the lockfile/manifest fails with an
# actionable message naming the derivation and the hash to refresh.
#
# Coverage (see --list): Go vendorHash derivations, npm npmDepsHash
# derivations (including nested lockfiles such as
# pkgs/cold-store-reaper/worker), Cargo crane derivations (pkgs/id — where
# `cargoLock = ./Cargo.lock` reads registry checksums directly from Cargo.lock
# and `outputHashesAttrs` only hashes `git+` sources, so registry-only bumps
# pass while `git+` / `git =` / added-or-deleted Cargo.lock changes fail closed
# without a default.nix refresh), and standalone flake.lock files
# (pkgs/id/flake.lock).
#
# Deliberate exclusions (not oversights):
#   * pkgs/latest-cli: prebuilt release binaries — version and hash live in
#     the same file, so a companion-change check cannot distinguish a
#     version bump from its hash refresh. Needs content-hash verification.
#   * Cross-repo locks (the openchamber standalone flake.lock): another
#     repository; this repo's CI cannot gate it.
#   * Automatic hash rewriting (bot): out of scope for this gate; the
#     repair companion lives in scripts/refresh-nix-dep-pins.sh
#     (#14195 bullet 2), and this gate's failure output points at it.
#   * #14315 id-store adaptation: tracked separately, not this slice.
#
# Venue: nightly schedule + workflow_dispatch
# (see .github/workflows/nix-dep-gate.yml). Repo CI doctrine is
# nightly-main, not PR-tier (see .github/ci-policy.md), so pre-merge
# gating is left to local invocation: run this script with
# --base/--head spanning the PR diff before requesting review.
#
# Usage:
#   scripts/check-nix-dep-gate.sh [options]
#
# Options:
#   --base <ref>    Diff base ref (default: origin/main).
#   --head <ref>    Diff head ref (default: HEAD).
#   --repo <dir>    Repository root to inspect (default: this repo).
#   --list          Print the covered derivation table and exit 0.
#   -h, --help      Show this help message.
#
# Exit codes:
#   0: Clean — no stale dependency bump in the diff.
#   1: STALE — a dependency input changed without its hash refresh.
#   2: Usage error, unreadable repo, or uncomputable diff (fail closed:
#      an unreadable tree is never "clean").
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/check-nix-dep-gate.sh [options]

Gate dependency bumps on their pinned Nix hash refresh (#14195): any
change to a derivation's dependency inputs must ship with the hash
refresh in the same diff.

Options:
  --base <ref>    Diff base ref (default: origin/main).
  --head <ref>    Diff head ref (default: HEAD).
  --repo <dir>    Repository root to inspect (default: this repo).
  --list          Print the covered derivation table and exit 0.
  -h, --help      Show this help message.

Exit codes:
  0: Clean — no stale dependency bump in the diff.
  1: STALE — a dependency input changed without its hash refresh.
  2: Usage error, unreadable repo, or uncomputable diff (fail closed).
EOF
}

# Manifest: derivation-dir | space-separated inputs | space-separated
# companions | refresh hint. All paths repo-relative.
manifest() {
  cat <<'EOF'
pkgs/mcpx | go.mod go.sum | package.nix | refresh vendorHash in pkgs/mcpx/package.nix (nix build .#mcpx with an empty hash to obtain the fresh one)
pkgs/identity | go.mod go.sum | package.nix | refresh vendorHash in pkgs/identity/package.nix
pkgs/fleet/placement | go.mod go.sum | package.nix | refresh vendorHash in pkgs/fleet/placement/package.nix
pkgs/grok-cli | package.json package-lock.json | default.nix | regenerate package-lock.json from the published package.json, then refresh npmDepsHash in pkgs/grok-cli/default.nix
pkgs/wrangler | package.json package-lock.json | default.nix | refresh npmDepsHash in pkgs/wrangler/default.nix
pkgs/lab-ops-hub | package.json package-lock.json | package.nix | refresh npmDepsHash in pkgs/lab-ops-hub/package.nix
pkgs/cf | package.json package-lock.json | default.nix | refresh npmDepsHash in pkgs/cf/default.nix
pkgs/command-code | package.json package-lock.json | default.nix | refresh npmDepsHash in pkgs/command-code/default.nix
pkgs/desktop-commander | package.json package-lock.json | default.nix | refresh npmDepsHash in pkgs/desktop-commander/default.nix
pkgs/cf-container-hello | package.json package-lock.json | package.nix | refresh npmDepsHash in pkgs/cf-container-hello/package.nix
pkgs/cold-store-reaper/worker | package.json package-lock.json | package.nix | refresh npmDepsHash in pkgs/cold-store-reaper/worker/package.nix
pkgs/supergateway | package.json package-lock.json | default.nix | verify the lockfile installs against the published tarball manifest first (that class diverges, #14140), then refresh npmDepsHash in pkgs/supergateway/default.nix
pkgs/id | Cargo.toml Cargo.lock | default.nix | update the crane outputHashesAttrs inputs covering git+ sources in pkgs/id/Cargo.lock in pkgs/id/default.nix
pkgs/id | flake.nix | flake.lock | re-lock pkgs/id/flake.lock against the new inputs
EOF
}

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "::error::check-nix-dep-gate: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
default_repo="$(cd "$(dirname "$script_path")/.." && pwd)"
base="origin/main"
head="HEAD"
repo="$default_repo"
list_only=0
seen_base=0
seen_head=0
seen_repo=0
arg_count=$#

while [[ $# -gt 0 ]]; do
  case "$1" in
  --base)
    if [[ $seen_base -eq 1 ]]; then
      echo "::error::Duplicate --base option." >&2
      exit 2
    fi
    seen_base=1
    if [[ $# -lt 2 || -z ${2:-} || $2 == -* ]]; then
      echo "::error::--base requires a non-empty ref." >&2
      exit 2
    fi
    base="$2"
    shift 2
    ;;
  --base=*)
    if [[ $seen_base -eq 1 ]]; then
      echo "::error::Duplicate --base option." >&2
      exit 2
    fi
    seen_base=1
    if [[ -z ${1#--base=} || ${1#--base=} == -* ]]; then
      echo "::error::--base requires a non-empty ref." >&2
      exit 2
    fi
    base="${1#--base=}"
    shift
    ;;
  --head)
    if [[ $seen_head -eq 1 ]]; then
      echo "::error::Duplicate --head option." >&2
      exit 2
    fi
    seen_head=1
    if [[ $# -lt 2 || -z ${2:-} || $2 == -* ]]; then
      echo "::error::--head requires a non-empty ref." >&2
      exit 2
    fi
    head="$2"
    shift 2
    ;;
  --head=*)
    if [[ $seen_head -eq 1 ]]; then
      echo "::error::Duplicate --head option." >&2
      exit 2
    fi
    seen_head=1
    if [[ -z ${1#--head=} || ${1#--head=} == -* ]]; then
      echo "::error::--head requires a non-empty ref." >&2
      exit 2
    fi
    head="${1#--head=}"
    shift
    ;;
  --repo)
    if [[ $seen_repo -eq 1 ]]; then
      echo "::error::Duplicate --repo option." >&2
      exit 2
    fi
    seen_repo=1
    if [[ $# -lt 2 || -z ${2:-} || $2 == -* ]]; then
      echo "::error::--repo requires a non-empty directory." >&2
      exit 2
    fi
    repo="$2"
    shift 2
    ;;
  --repo=*)
    if [[ $seen_repo -eq 1 ]]; then
      echo "::error::Duplicate --repo option." >&2
      exit 2
    fi
    seen_repo=1
    if [[ -z ${1#--repo=} || ${1#--repo=} == -* ]]; then
      echo "::error::--repo requires a non-empty directory." >&2
      exit 2
    fi
    repo="${1#--repo=}"
    shift
    ;;
  --list)
    if [[ $arg_count -ne 1 ]]; then
      echo "::error::--list must be the only argument." >&2
      exit 2
    fi
    list_only=1
    shift
    ;;
  -h | --help)
    if [[ $arg_count -ne 1 ]]; then
      echo "::error::--help must be the only argument." >&2
      exit 2
    fi
    usage
    exit 0
    ;;
  -*)
    echo "::error::Unknown option: $1" >&2
    usage >&2
    exit 2
    ;;
  *)
    echo "::error::Unexpected positional argument: $1 (this gate takes options only)" >&2
    usage >&2
    exit 2
    ;;
  esac
done

# Padded or control-bearing values are usage errors (#23878): a
# newline in a ref would forge ::error:: lines in the diagnostics
# below, and padding is never part of a ref or path the caller meant.
for value in "$base" "$head" "$repo"; do
  if [[ $value =~ ^[[:space:]] || $value =~ [[:space:]]$ || $value =~ [[:cntrl:]] ]]; then
    echo "::error::Option values must not be padded or contain control characters." >&2
    exit 2
  fi
done

if [[ $list_only -eq 1 ]]; then
  printf '%-32s | %-32s | %-22s\n' "DERIVATION" "INPUTS" "COMPANION"
  manifest | while IFS='|' read -r dir inputs companions _hint; do
    printf '%-32s | %-32s | %-22s\n' "$(echo "$dir" | tr -d ' ')" "$(echo "$inputs" | tr -s ' ')" "$(echo "$companions" | tr -s ' ')"
  done
  exit 0
fi

if [[ ! -d $repo/.git && ! -f $repo/.git ]]; then
  echo "::error::Not a git repository: $repo" >&2
  exit 2
fi

# Fail closed: an uncomputable diff is never "clean" (same stance as the
# retirement gate's unreadable-config rule, #5610).
# GIT_DIR/GIT_WORK_TREE in the caller's environment would redirect
# git away from the named --repo tree (#23878); strip redirection
# variables, and --no-renames so a renamed-away input still lists its
# old path instead of only the rename destination. --name-status, not
# --name-only: a companion file DELETED in the diff is not a hash
# refresh (#23920) — its removed hash line would otherwise match the
# hash-bearing-line grep below, and a deleted .lock companion would
# count on "any change".
run_git() {
  env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE \
    -u GIT_OBJECT_DIRECTORY -u GIT_ALTERNATE_OBJECT_DIRECTORIES \
    -u GIT_COMMON_DIR \
    git -C "$repo" "$@"
}

# Crane derivations that pass `cargoLock = ./Cargo.lock` directly only pin
# hashes in Nix (`outputHashes` / `outputHashesAttrs`) for `git+` sources;
# crates.io registry crates carry their checksums inside Cargo.lock itself.
# Return 0 (refresh REQUIRED — fail closed) unless we can prove:
#   1. $dir/$companion exists at $head, defines `cargoLock =`, and does NOT
#      define `cargoHash =` or `vendorHash =` (non-crane derivations always
#      require a hash refresh).
#   2. $dir/Cargo.lock exists at both $base and $head and was not added,
#      deleted, or type-changed (status must be absent or M).
#   3. $dir/Cargo.toml was not deleted or renamed away.
#   4. $dir/Cargo.lock diff has zero added/removed `git+` or non-registry
#      `source =` lines (and is not binary).
#   5. Every changed Cargo.toml under $dir (excluding preservation/fixtures/)
#      has zero added/removed `git =`, `rev =`, `branch =`, or `tag =` specs.
crane_cargolock_needs_refresh() {
  local dir="$1" companion="$2"
  local nix_src nix_code lock_status lock_diff lock_delta source_lines
  local toml_file toml_diff toml_delta

  # 1. Companion must exist at $head and use crane cargoLock (no cargoHash/vendorHash).
  nix_src="$(run_git show "$head:$dir/$companion" 2>/dev/null)" || return 0
  nix_code="$(sed -E 's/[[:space:]]+#.*$//' <<<"$nix_src" | grep -vE '^[[:space:]]*#' || true)"
  if grep -E '(^|[^A-Za-z0-9_-])(cargoHash|vendorHash)[[:space:]]*=' <<<"$nix_code" >/dev/null; then
    return 0
  fi
  if ! grep -E '(^|[^A-Za-z0-9_-])cargoLock[[:space:]]*=' <<<"$nix_code" >/dev/null; then
    return 0
  fi

  # 2. Cargo.lock must exist at both base and head and not be added/deleted/typechanged.
  run_git cat-file -e "$base:$dir/Cargo.lock" 2>/dev/null || return 0
  run_git cat-file -e "$head:$dir/Cargo.lock" 2>/dev/null || return 0
  lock_status="$(awk -F '\t' -v p="$dir/Cargo.lock" '$2 == p { print $1 }' <<<"$changed_status")"
  if [[ -n $lock_status && $lock_status != "M" ]]; then
    return 0
  fi

  # 3. Root Cargo.toml must not have been deleted/renamed away.
  if grep -qxF "$(printf 'D\t%s' "$dir/Cargo.toml")" <<<"$changed_status"; then
    return 0
  fi

  # 4. Inspect Cargo.lock diff for any git+ or non-registry source changes.
  if [[ -n $lock_status ]]; then
    lock_diff="$(run_git diff --no-renames "$base" "$head" -- "$dir/Cargo.lock" 2>/dev/null)" || return 0
    if grep -E '^Binary files ' <<<"$lock_diff" >/dev/null; then
      return 0
    fi
    lock_delta="$(awk '/^(\+\+\+|---) / { next } /^[+-]/ { print }' <<<"$lock_diff")"
    if grep -E '[("]git\+' <<<"$lock_delta" >/dev/null; then
      return 0
    fi
    source_lines="$(grep -E '^[+-][[:space:]]*source[[:space:]]*=' <<<"$lock_delta" || true)"
    if [[ -n $source_lines ]] && grep -vE '^[+-][[:space:]]*source[[:space:]]*=[[:space:]]*"(registry|sparse)\+' <<<"$source_lines" >/dev/null; then
      return 0
    fi
  fi

  # 5. Inspect changed Cargo.toml files under $dir for git dependency spec changes.
  while IFS= read -r toml_file; do
    case "$toml_file" in
    "$dir/preservation/fixtures/"*) continue ;;
    "$dir/Cargo.toml" | "$dir/"*"/Cargo.toml") ;;
    *) continue ;;
    esac
    toml_diff="$(run_git diff --no-renames "$base" "$head" -- "$toml_file" 2>/dev/null)" || return 0
    if grep -E '^Binary files ' <<<"$toml_diff" >/dev/null; then
      return 0
    fi
    toml_delta="$(awk '/^(\+\+\+|---) / { next } /^[+-]/ { print }' <<<"$toml_diff" |
      sed -E 's/^[+-]//; s/[[:space:]]+#.*$//' | grep -vE '^[[:space:]]*#' || true)"
    if grep -E '(^|[.,{[:space:]])(git|rev|branch|tag)[[:space:]]*=' <<<"$toml_delta" >/dev/null; then
      return 0
    fi
  done <<<"$changed"

  return 1
}

changed_status="$(run_git diff --no-renames --name-status "$base" "$head" -- 2>/dev/null)" || {
  echo "::error::Cannot compute diff $base..$head in $repo; failing closed (exit 2)." >&2
  exit 2
}
changed="$(printf '%s\n' "$changed_status" | cut -f2-)"

violations=0
checked=0
while IFS='|' read -r dir inputs companions hint; do
  dir="$(echo "$dir" | tr -d '[:space:]')"
  [[ -z $dir ]] && continue
  checked=$((checked + 1))
  is_crane_row=0
  if [[ $dir == "pkgs/id" && $inputs == *"Cargo.lock"* ]]; then
    is_crane_row=1
  fi
  input_hit=""
  for input in $inputs; do
    input="$(echo "$input" | tr -d '[:space:]')"
    [[ -z $input ]] && continue
    if printf '%s\n' "$changed" | grep -qxF "$dir/$input"; then
      input_hit="$dir/$input"
      break
    fi
  done
  if [[ -z $input_hit && $is_crane_row -eq 1 ]]; then
    while IFS= read -r candidate; do
      case "$candidate" in
      "$dir/crates/"*"/Cargo.toml" | "$dir/vendor/"*"/Cargo.toml")
        input_hit="$candidate"
        break
        ;;
      esac
    done <<<"$changed"
  fi
  [[ -z $input_hit ]] && continue
  companion_hit=""
  for companion in $companions; do
    companion="$(echo "$companion" | tr -d '[:space:]')"
    [[ -z $companion ]] && continue
    if printf '%s\n' "$changed_status" | grep -qxF "$(printf 'D\t%s' "$dir/$companion")"; then
      # Deleted companion (#23920): removing the derivation/lockfile
      # is the opposite of refreshing its pin — never a refresh.
      continue
    fi
    if printf '%s\n' "$changed" | grep -qxF "$dir/$companion"; then
      # A comment-only touch of the companion does not refresh the
      # pinned hash (#23878): the companion diff must change a
      # hash-bearing line. A lockfile companion (flake.lock) is the
      # pin itself, so any change to it counts.
      if [[ $companion == *.lock ]]; then
        companion_hit="$dir/$companion"
        break
      fi
      companion_diff="$(run_git diff --no-renames "$base" "$head" -- "$dir/$companion" 2>/dev/null)" || companion_diff=""
      # Only an ADDED, non-comment hash-bearing line is a refresh
      # (#24043): a removed hash line is a deleted pin, and a hash
      # spelled in a comment leaves the real pin untouched — both
      # certified as refreshes when '^[+-]' lines were grepped raw.
      if printf '%s\n' "$companion_diff" |
        grep -E '^\+' | grep -vE '^\+\+\+' |
        sed -E 's/^\+[[:space:]]*//; s/[[:space:]]#.*$//; s#(^|[[:space:]])//.*$#\1#' |
        grep -vE '^(#|//)' |
        grep -qE '[A-Za-z]*[Hh]ash[[:space:]]*[:=]|integrity[[:space:]]*[:=]|sha256-[A-Za-z0-9+/=]{20,}'; then
        companion_hit="$dir/$companion"
        break
      fi
    fi
  done
  if [[ -z $companion_hit && $is_crane_row -eq 1 ]]; then
    crane_companion="$(echo "$companions" | tr -d '[:space:]')"
    if ! crane_cargolock_needs_refresh "$dir" "$crane_companion"; then
      echo "Dep gate OK: $input_hit is a crane cargoLock registry-only update (no git+ change requiring $dir/$crane_companion outputHashesAttrs refresh)."
      continue
    fi
  fi
  if [[ -z $companion_hit ]]; then
    echo "::error::Stale Nix hash (#14195): $input_hit changed without its pinned-hash refresh." >&2
    echo "  Derivation: $dir — hint: $(echo "$hint" | sed 's/^ *//')" >&2
    echo "  Repair: run scripts/refresh-nix-dep-pins.sh on this branch to regenerate the pin in place (#14195 bullet 2)." >&2
    violations=$((violations + 1))
  else
    echo "Dep gate OK: $input_hit ships with $companion_hit."
  fi
done < <(manifest)

if [[ $violations -gt 0 ]]; then
  echo "::error::Nix dependency gate FAILED: $violations stale bump(s) in $base..$head (#14195)." >&2
  exit 1
fi

echo "Nix dependency gate OK: no stale bump across $checked covered derivation(s) ($base..$head)."
exit 0
