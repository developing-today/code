#!/usr/bin/env bash
# Same-PR Nix pin refresh (#14195, bullet 2) — companion to the gate.
#
# The gate (scripts/check-nix-dep-gate.sh, slice 1) blocks a dependency
# bump that lands without its pinned Nix hash refresh. This script is
# the repair path the gate's failure message points at: run it on a
# bump branch and it regenerates the stale pins in place, so the bump
# PR itself carries the refresh the gate demands.
#
# Coverage is the gate's covered-derivation table (read live from the
# gate's --list, so the two can never drift on WHICH derivations are
# covered). Per-row refresh modes:
#
#   npm rows        Regenerate npmDepsHash with prefetch-npm-deps
#                   against the row's package-lock.json. Honours an
#                   explicit npmDepsFetcherVersion in the companion
#                   file. This is a pure function of the lockfile, so
#                   no per-package build is needed.
#   flake-lock row  Re-lock pkgs/id/flake.lock against pkgs/id/flake.nix
#                   (`nix flake lock` in that directory).
#   go/cargo rows   MANUAL in this slice: vendorHash has no standalone
#                   prefetcher (it is the output of the derivation's
#                   own vendor build), and the pkgs/id crane inputs are
#                   plural. The script prints the gate's refresh hint
#                   and reports the row unrefreshed (exit 1) instead of
#                   guessing.
#
# Deliberate exclusions mirror the gate's: pkgs/supergateway IS
# refreshed, but the script prints the #14140 warning first — that
# class can diverge from the published tarball manifest, in which case
# no hash refresh can make it build and the lockfile must be restored
# instead.
#
# The script edits the working tree only; committing the result into
# the bump PR is the caller's step (the nix-dep-refresh workflow does
# it for dispatched runs). With --dry-run it changes nothing and exits
# 1 when any stale row would be refreshed or needs manual attention.
#
# Argument contract (#3352): the whole command line is declared here
# and parsed strictly before any subprocess, network, or file write;
# anything unaccounted for is a usage error (exit 2).
#
# Usage:
#   scripts/refresh-nix-dep-pins.sh [options]
#
# Options:
#   --base <ref>       Diff base ref (default: origin/main).
#   --head <ref>       Diff head ref (default: HEAD).
#   --repo <dir>       Repository root to inspect (default: this repo).
#   --only <dir>       Refresh only this derivation dir (repeatable;
#                      forces the row even when the diff is clean).
#   --all              Attempt every covered row, diff or not.
#   --dry-run          Compute and report, change nothing.
#   --prefetch-cmd <s> Command prefix that runs prefetch-npm-deps
#                      (default: "nix run nixpkgs#prefetch-npm-deps --").
#   --nix-cmd <s>      Nix binary for the flake-lock row (default: nix).
#   --list             Print the refresh table and exit 0.
#   -h, --help         Show this help message.
#
# Exit codes:
#   0: No stale row remains (nothing stale, or every stale row
#      refreshed and written).
#   1: At least one stale row was not refreshed (manual row, compute
#      failure, or --dry-run found work to do).
#   2: Usage error, unreadable repo, or uncomputable diff (fail
#      closed: an unreadable tree is never "refreshed").
set -euo pipefail

# Strip caller git-redirection env (#24142): inherited GIT_DIR etc.
# would redirect git -C "$repo" diff/status/hash-object/checkout to a
# decoy repo/index instead of the named --repo tree.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

usage() {
  cat <<'EOF'
Usage: scripts/refresh-nix-dep-pins.sh [options]

Regenerate stale pinned Nix hashes for a dependency bump (#14195):
the repair companion to scripts/check-nix-dep-gate.sh.

Options:
  --base <ref>       Diff base ref (default: origin/main).
  --head <ref>       Diff head ref (default: HEAD).
  --repo <dir>       Repository root to inspect (default: this repo).
  --only <dir>       Refresh only this derivation dir (repeatable).
  --all              Attempt every covered row, diff or not.
  --dry-run          Compute and report, change nothing.
  --prefetch-cmd <s> Command prefix for prefetch-npm-deps.
  --nix-cmd <s>      Nix binary for the flake-lock row (default: nix).
  --list             Print the refresh table and exit 0.
  -h, --help         Show this help message.

Exit codes:
  0: No stale row remains.
  1: A stale row was not refreshed (manual, failed, or dry-run).
  2: Usage error or uncomputable state (fail closed).
EOF
}

# Refresh metadata, keyed by "dir|inputs" exactly as the gate's --list
# prints them. The gate owns coverage; this table owns HOW a row is
# refreshed. The contract tests assert every gate row has an entry
# here, so a new gate row cannot silently lack a refresh mode.
# Format: dir|inputs|kind|hash-attr
refresh_meta() {
  cat <<'EOF'
pkgs/mcpx|go.mod go.sum|go|vendorHash
pkgs/identity|go.mod go.sum|go|vendorHash
pkgs/fleet/placement|go.mod go.sum|go|vendorHash
pkgs/grok-cli|package.json package-lock.json|npm|npmDepsHash
pkgs/wrangler|package.json package-lock.json|npm|npmDepsHash
pkgs/lab-ops-hub|package.json package-lock.json|npm|npmDepsHash
pkgs/cf|package.json package-lock.json|npm|npmDepsHash
pkgs/command-code|package.json package-lock.json|npm|npmDepsHash
pkgs/desktop-commander|package.json package-lock.json|npm|npmDepsHash
pkgs/cf-container-hello|package.json package-lock.json|npm|npmDepsHash
pkgs/cold-store-reaper/worker|package.json package-lock.json|npm|npmDepsHash
pkgs/supergateway|package.json package-lock.json|npm|npmDepsHash
pkgs/id|Cargo.toml Cargo.lock|cargo|
pkgs/id|flake.nix|flake-lock|
EOF
}

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "::error::refresh-nix-dep-pins: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
default_repo="$(cd "$(dirname "$script_path")/.." && pwd)"
base="origin/main"
head="HEAD"
repo="$default_repo"
dry_run=0
all_rows=0
list_only=0
prefetch_cmd="nix run nixpkgs#prefetch-npm-deps --"
nix_cmd="nix"
only_dirs=()
declare -A seen_scalar=()
mark_scalar() {
  # Duplicate scalar options must not silently last-win (#23810).
  if [[ -n ${seen_scalar[$1]:-} ]]; then
    echo "::error::Option $1 given more than once." >&2
    exit 2
  fi
  seen_scalar[$1]=1
}

while [[ $# -gt 0 ]]; do
  case "$1" in
  --base)
    mark_scalar --base
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--base requires a non-empty ref." >&2
      exit 2
    }
    base="$2"
    shift 2
    ;;
  --base=*)
    mark_scalar --base
    [[ -n ${1#--base=} ]] || {
      echo "::error::--base requires a non-empty ref." >&2
      exit 2
    }
    base="${1#--base=}"
    shift
    ;;
  --head)
    mark_scalar --head
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--head requires a non-empty ref." >&2
      exit 2
    }
    head="$2"
    shift 2
    ;;
  --head=*)
    mark_scalar --head
    [[ -n ${1#--head=} ]] || {
      echo "::error::--head requires a non-empty ref." >&2
      exit 2
    }
    head="${1#--head=}"
    shift
    ;;
  --repo)
    mark_scalar --repo
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--repo requires a non-empty directory." >&2
      exit 2
    }
    repo="$2"
    shift 2
    ;;
  --repo=*)
    mark_scalar --repo
    [[ -n ${1#--repo=} ]] || {
      echo "::error::--repo requires a non-empty directory." >&2
      exit 2
    }
    repo="${1#--repo=}"
    shift
    ;;
  --only)
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--only requires a non-empty directory." >&2
      exit 2
    }
    for existing in "${only_dirs[@]}"; do
      if [[ $existing == "$2" ]]; then
        echo "::error::--only $2 given more than once." >&2
        exit 2
      fi
    done
    only_dirs+=("$2")
    shift 2
    ;;
  --only=*)
    [[ -n ${1#--only=} ]] || {
      echo "::error::--only requires a non-empty directory." >&2
      exit 2
    }
    for existing in "${only_dirs[@]}"; do
      if [[ $existing == "${1#--only=}" ]]; then
        echo "::error::--only ${1#--only=} given more than once." >&2
        exit 2
      fi
    done
    only_dirs+=("${1#--only=}")
    shift
    ;;
  --all)
    all_rows=1
    shift
    ;;
  --dry-run)
    dry_run=1
    shift
    ;;
  --prefetch-cmd)
    mark_scalar --prefetch-cmd
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--prefetch-cmd requires a non-empty command." >&2
      exit 2
    }
    prefetch_cmd="$2"
    shift 2
    ;;
  --prefetch-cmd=*)
    mark_scalar --prefetch-cmd
    [[ -n ${1#--prefetch-cmd=} ]] || {
      echo "::error::--prefetch-cmd requires a non-empty command." >&2
      exit 2
    }
    prefetch_cmd="${1#--prefetch-cmd=}"
    shift
    ;;
  --nix-cmd)
    mark_scalar --nix-cmd
    [[ $# -ge 2 && -n ${2:-} ]] || {
      echo "::error::--nix-cmd requires a non-empty command." >&2
      exit 2
    }
    nix_cmd="$2"
    shift 2
    ;;
  --nix-cmd=*)
    mark_scalar --nix-cmd
    [[ -n ${1#--nix-cmd=} ]] || {
      echo "::error::--nix-cmd requires a non-empty command." >&2
      exit 2
    }
    nix_cmd="${1#--nix-cmd=}"
    shift
    ;;
  --list)
    list_only=1
    shift
    ;;
  -h | --help)
    # Help must be the whole command line (#23810).
    if [[ $# -ne 1 ]]; then
      echo "::error::--help takes no other arguments." >&2
      usage >&2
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
    echo "::error::Unexpected positional argument: $1 (this script takes options only)" >&2
    usage >&2
    exit 2
    ;;
  esac
done

gate="$repo/scripts/check-nix-dep-gate.sh"
if [[ ! -x $gate ]]; then
  echo "::error::Gate script not found or not executable: $gate" >&2
  exit 2
fi

# Coverage table from the gate (single source of truth): rows of
# "dir|inputs|companion", whitespace-trimmed.
coverage_rows() {
  "$gate" --list | tail -n +2 | while IFS='|' read -r dir inputs companion; do
    dir="$(echo "$dir" | tr -d '[:space:]')"
    inputs="$(echo "$inputs" | tr -s ' ' | sed 's/^ //; s/ $//')"
    companion="$(echo "$companion" | tr -d '[:space:]')"
    [[ -z $dir ]] && continue
    printf '%s|%s|%s\n' "$dir" "$inputs" "$companion"
  done
}

meta_for() {
  # $1 = dir, $2 = inputs; prints "kind|attr" or nothing.
  refresh_meta | while IFS='|' read -r mdir minputs mkind mattr; do
    if [[ $mdir == "$1" && $minputs == "$2" ]]; then
      printf '%s|%s\n' "$mkind" "$mattr"
    fi
  done
}

if [[ $list_only -eq 1 ]]; then
  printf '%-32s | %-32s | %-10s | %s\n' "DERIVATION" "INPUTS" "KIND" "HASH ATTR"
  while IFS='|' read -r dir inputs _companion; do
    meta="$(meta_for "$dir" "$inputs")"
    kind="${meta%%|*}"
    attr="${meta##*|}"
    [[ -z $kind ]] && kind="UNMAPPED"
    printf '%-32s | %-32s | %-10s | %s\n' "$dir" "$inputs" "$kind" "$attr"
  done < <(coverage_rows)
  exit 0
fi

if [[ ! -d $repo/.git && ! -f $repo/.git ]]; then
  echo "::error::Not a git repository: $repo" >&2
  exit 2
fi

# Fail closed, same stance as the gate: an uncomputable diff is never
# "nothing to refresh".
changed="$(git -C "$repo" diff --name-only "$base" "$head" -- 2>/dev/null)" || {
  echo "::error::Cannot compute diff $base..$head in $repo; failing closed (exit 2)." >&2
  exit 2
}
# The refresh edits the working tree at $head; uncommitted lockfile
# changes are also refresh triggers (a bump being prepared locally).
wt_changed="$(git -C "$repo" status --porcelain --untracked-files=no 2>/dev/null | sed 's/^...//')" || {
  echo "::error::Cannot read working-tree status in $repo; failing closed (exit 2)." >&2
  exit 2
}
all_changed="$(printf '%s\n%s\n' "$changed" "$wt_changed" | sort -u)"

in_changed() {
  printf '%s\n' "$all_changed" | grep -qxF "$1"
}

is_only() {
  [[ ${#only_dirs[@]} -eq 0 ]] && return 0
  local d
  for d in "${only_dirs[@]}"; do [[ $d == "$1" ]] && return 0; done
  return 1
}

unrefreshed=0
refreshed_count=0
fresh_count=0
# Set by refresh_* on every call: refreshed | fresh | failed.
outcome=""

refresh_npm() {
  # $1 dir, $2 companion(rel path), $3 attr. Returns 0 when the pin is
  # fresh after the call (already fresh, or refreshed+written), 1 when
  # not (dry-run would-refresh, compute failure, ambiguous file).
  local dir="$1" companion="$2" attr="$3"
  local cfile="$repo/$companion"
  local lockfile="$repo/$dir/package-lock.json"
  outcome="failed"
  if [[ ! -f $cfile || ! -f $lockfile ]]; then
    echo "::error::Refresh FAILED for $dir: missing $companion or $dir/package-lock.json." >&2
    return 1
  fi
  local count
  count="$(grep -cE "${attr}[[:space:]]*=[[:space:]]*\"sha256-" "$cfile" || true)"
  if [[ $count -ne 1 ]]; then
    echo "::error::Refresh MANUAL for $dir: expected exactly one ${attr} assignment in $companion, found $count; not guessing." >&2
    return 1
  fi
  local current
  current="$(grep -oE "${attr}[[:space:]]*=[[:space:]]*\"sha256-[A-Za-z0-9+/]+={0,2}\"" "$cfile" | grep -oE 'sha256-[A-Za-z0-9+/]+={0,2}' | head -1)"
  # Honour an explicit fetcher version (buildNpmPackage's
  # npmDepsFetcherVersion changes the FOD hash). Current
  # prefetch-npm-deps reads the version only from the
  # NPM_FETCHER_VERSION env var: a --fetcher-version flag is parsed
  # as a lockfile path and fails with ENOENT (#23248).
  local -a cmd=($prefetch_cmd)
  local fver
  fver="$(grep -oE 'npmDepsFetcherVersion[[:space:]]*=[[:space:]]*[0-9]+' "$cfile" | grep -oE '[0-9]+$' | head -1 || true)"
  if [[ -n $fver ]]; then
    cmd=(env "NPM_FETCHER_VERSION=$fver" "${cmd[@]}")
  fi
  local computed
  if ! computed="$("${cmd[@]}" "$lockfile" 2>/dev/null | grep -E '^sha256-[A-Za-z0-9+/]+={0,2}$' | tail -1)"; then
    computed=""
  fi
  if [[ -z $computed ]]; then
    echo "::error::Refresh FAILED for $dir: prefetch-npm-deps produced no SRI hash for $dir/package-lock.json (pin left untouched)." >&2
    return 1
  fi
  if [[ $computed == "$current" ]]; then
    echo "Pin fresh: $dir $attr already matches $dir/package-lock.json."
    outcome="fresh"
    return 0
  fi
  if [[ $dir == "pkgs/supergateway" ]]; then
    echo "  WARNING (#14140): supergateway's lockfile must install against the published tarball manifest; if it diverged, restore the lockfile instead of refreshing the hash." >&2
  fi
  if [[ $dry_run -eq 1 ]]; then
    echo "Would refresh: $dir $attr $current -> $computed (dry-run; nothing written)."
    return 1
  fi
  # Rewrite the single assignment line in place.
  local tmp
  tmp="$(mktemp)"
  if [[ -z $tmp || ! -f $tmp ]]; then
    echo "::error::Refresh FAILED for $dir: mktemp failed creating the rewrite temp file (pin left untouched)." >&2
    return 1
  fi
  sed -E "s|(${attr}[[:space:]]*=[[:space:]]*\")sha256-[A-Za-z0-9+/]+={0,2}(\")|\1${computed}\2|" "$cfile" >"$tmp"
  if ! grep -qF "${attr}" "$tmp" || ! grep -qF "$computed" "$tmp"; then
    rm -f "$tmp"
    echo "::error::Refresh FAILED for $dir: rewrite of $companion did not land (pin left untouched)." >&2
    return 1
  fi
  cat "$tmp" >"$cfile"
  rm -f "$tmp"
  echo "Refreshed: $dir $attr $current -> $computed in $companion."
  outcome="refreshed"
  return 0
}

refresh_flake_lock() {
  # $1 dir (pkgs/id). Re-lock; in dry-run, restore the file afterwards.
  local dir="$1"
  local lockfile="$repo/$dir/flake.lock"
  outcome="failed"
  if [[ ! -f $lockfile ]]; then
    echo "::error::Refresh FAILED for $dir: missing $dir/flake.lock." >&2
    return 1
  fi
  local before
  before="$(git -C "$repo" hash-object "$lockfile")"
  if ! (cd "$repo/$dir" && "$nix_cmd" flake lock >/dev/null 2>&1); then
    echo "::error::Refresh FAILED for $dir: 'nix flake lock' failed in $dir (lock left as-is)." >&2
    git -C "$repo" checkout -- "$dir/flake.lock" 2>/dev/null || true
    return 1
  fi
  local after
  after="$(git -C "$repo" hash-object "$lockfile")"
  if [[ $before == "$after" ]]; then
    echo "Pin fresh: $dir/flake.lock already matches $dir/flake.nix."
    outcome="fresh"
    return 0
  fi
  if [[ $dry_run -eq 1 ]]; then
    git -C "$repo" checkout -- "$dir/flake.lock" 2>/dev/null || {
      echo "::error::Refresh FAILED for $dir: dry-run could not restore $dir/flake.lock." >&2
      return 1
    }
    echo "Would refresh: $dir/flake.lock re-locked against $dir/flake.nix (dry-run; restored)."
    return 1
  fi
  echo "Refreshed: $dir/flake.lock re-locked against $dir/flake.nix."
  outcome="refreshed"
  return 0
}

while IFS='|' read -r dir inputs companion; do
  meta="$(meta_for "$dir" "$inputs")"
  kind="${meta%%|*}"
  attr="${meta##*|}"
  is_only "$dir" || continue

  # Stale = an input changed without the companion changing (the
  # gate's rule), or the row is forced (--all / --only).
  stale=0
  if [[ $all_rows -eq 1 || ${#only_dirs[@]} -gt 0 ]]; then
    stale=1
  else
    input_hit=0
    for input in $inputs; do
      if in_changed "$dir/$input"; then
        input_hit=1
        break
      fi
    done
    if [[ $input_hit -eq 1 ]] && ! in_changed "$dir/$companion"; then
      stale=1
    fi
  fi
  [[ $stale -eq 0 ]] && continue

  case "$kind" in
  npm)
    refresh_npm "$dir" "$dir/$companion" "$attr" || true
    case "$outcome" in
    refreshed) refreshed_count=$((refreshed_count + 1)) ;;
    fresh) fresh_count=$((fresh_count + 1)) ;;
    *) unrefreshed=$((unrefreshed + 1)) ;;
    esac
    ;;
  flake-lock)
    refresh_flake_lock "$dir" || true
    case "$outcome" in
    refreshed) refreshed_count=$((refreshed_count + 1)) ;;
    fresh) fresh_count=$((fresh_count + 1)) ;;
    *) unrefreshed=$((unrefreshed + 1)) ;;
    esac
    ;;
  go | cargo)
    echo "Refresh MANUAL for $dir ($kind): no standalone prefetcher for $attr in this slice — refresh it by the gate's hint for $dir and re-run the gate." >&2
    unrefreshed=$((unrefreshed + 1))
    ;;
  *)
    echo "::error::Refresh UNMAPPED for $dir ($inputs): the gate covers this row but refresh_meta has no entry; add one (contract tests enforce this)." >&2
    unrefreshed=$((unrefreshed + 1))
    ;;
  esac
done < <(coverage_rows)

echo "Nix pin refresh: $refreshed_count refreshed, $fresh_count already fresh, $unrefreshed unrefreshed."
if [[ $unrefreshed -gt 0 ]]; then
  exit 1
fi
exit 0
