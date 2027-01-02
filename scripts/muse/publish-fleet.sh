#!/usr/bin/env bash
# publish-fleet.sh — build the static fleet binary for Muse and upload it as
# a GitHub release asset on developing-today/code.
#
#   scripts/muse/publish-fleet.sh [REV]                       # default: origin/main
#   scripts/muse/publish-fleet.sh --build-only <DIR> [REV]    # build + verify into <DIR>, no gh upload
#   scripts/muse/publish-fleet.sh --from-dir <DIR> [REV]      # verify + publish pre-built assets from <DIR>
#
# Prints the tag and sha256 to pin in scripts/muse/bootstrap.sh.
# Needs nix, git and gh (logged in with repo scope). Re-running for the same
# rev re-uses the existing release when its asset matches.
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# fetch/worktree some other tree than the cwd worktree, and the release
# would be built from that decoy (#24209, the #24071 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
# Command line: optional --build-only <DIR> or --from-dir <DIR> (mutually
# exclusive), plus at most one positional REV; checked before any subprocess
# (doc/agents/operator-script-argument-contract.md, #3352).
MODE="full"
ASSET_DIR=""
REV_ARG=""
while [ $# -gt 0 ]; do
  case "$1" in
  -h | --help)
    sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  --build-only)
    if [ "$MODE" != "full" ]; then
      echo "publish-fleet: --build-only and --from-dir are mutually exclusive" >&2
      exit 2
    fi
    if [ $# -lt 2 ] || [ -z "${2-}" ] || [[ "$2" == -* ]]; then
      echo "publish-fleet: --build-only requires a directory argument" >&2
      exit 2
    fi
    MODE="build-only"
    ASSET_DIR="$2"
    shift 2
    ;;
  --from-dir)
    if [ "$MODE" != "full" ]; then
      echo "publish-fleet: --build-only and --from-dir are mutually exclusive" >&2
      exit 2
    fi
    if [ $# -lt 2 ] || [ -z "${2-}" ] || [[ "$2" == -* ]]; then
      echo "publish-fleet: --from-dir requires a directory argument" >&2
      exit 2
    fi
    MODE="from-dir"
    ASSET_DIR="$2"
    shift 2
    ;;
  -*)
    echo "publish-fleet: unknown flag $1" >&2
    exit 2
    ;;
  *)
    if [ -n "$REV_ARG" ]; then
      echo "publish-fleet: takes at most one REV, got extra argument $1" >&2
      exit 2
    fi
    REV_ARG="$1"
    shift
    ;;
  esac
done

REPO=developing-today/code
ASSET=fleet-x86_64-linux-musl
RETRY_DELAY="${PUBLISH_RETRY_DELAY_SECONDS:-15}"

if [ "$MODE" = "from-dir" ] && [[ "$REV_ARG" =~ ^[0-9a-f]{40}$ ]]; then
  rev="$REV_ARG"
else
  root=$(git rev-parse --show-toplevel)
  git -C "$root" fetch -q origin main
  rev=$(git -C "$root" rev-parse "${REV_ARG:-origin/main}")
fi
short=${rev:0:7}
tag="fleet-static-$short"

retry_gh() {
  local attempt
  for attempt in 1 2 3; do
    if "$@"; then
      return 0
    fi
    if [ "$attempt" -eq 3 ]; then
      echo "publish-fleet: gh command failed after 3 attempts: $*" >&2
      return 1
    fi
    echo "publish-fleet: gh command failed (attempt ${attempt}/3); retrying in ${RETRY_DELAY}s" >&2
    sleep "$RETRY_DELAY"
  done
}

publish_from_dir() {
  local dir="$1"
  local bin_path="$dir/$ASSET"
  local sidecar_path="$dir/$ASSET.sha256"
  if [ ! -f "$bin_path" ] || [ ! -f "$sidecar_path" ]; then
    echo "publish-fleet: missing $ASSET or $ASSET.sha256 in $dir" >&2
    exit 1
  fi
  local sidecar_sum actual_sum
  sidecar_sum=$(awk '{print $1; exit}' "$sidecar_path")
  sidecar_sum=${sidecar_sum,,}
  actual_sum=$(sha256sum "$bin_path" | cut -d' ' -f1)
  actual_sum=${actual_sum,,}
  if ! [[ "$sidecar_sum" =~ ^[0-9a-f]{64}$ ]] || [ "$actual_sum" != "$sidecar_sum" ]; then
    echo "publish-fleet: sha256 mismatch for $bin_path (sidecar=$sidecar_sum actual=$actual_sum)" >&2
    exit 1
  fi
  if gh release view "$tag" -R "$REPO" >/dev/null 2>&1; then
    gh release download "$tag" -R "$REPO" -p "$ASSET.sha256" -O - 2>/dev/null | grep -q "^$actual_sum " ||
      retry_gh gh release upload "$tag" -R "$REPO" --clobber "$bin_path" "$sidecar_path"
  else
    retry_gh gh release create "$tag" -R "$REPO" --target "$rev" --prerelease \
      --title "fleet static build $short" \
      --notes "Static musl fleet binary (full profile, includes bridge) built from $rev with \`nix build .#fleet-static\`. Used by scripts/muse/bootstrap.sh." \
      "$bin_path" "$sidecar_path"
  fi
  echo "tag=$tag"
  echo "sha256=$actual_sum"
}

if [ "$MODE" = "from-dir" ]; then
  publish_from_dir "$ASSET_DIR"
  exit 0
fi

# || work="" keeps the guard reachable under set -e when mktemp fails.
# An empty result must fail by name here (#24179): every derived path
# would otherwise anchor at the filesystem root (/src, /result).
work=$(mktemp -d) || work=""
if [ -z "$work" ] || [ ! -d "$work" ]; then
  echo "publish-fleet: mktemp -d failed creating the work directory; refusing to build through an empty path" >&2
  exit 1
fi
trap 'git -C "$root" worktree remove --force "$work/src" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
git -C "$root" worktree add -q --detach "$work/src" "$rev"
nix build "$work/src#fleet-static" -o "$work/result"
bin="$work/result/bin/fleet"
file -L "$bin" | grep -q 'statically linked\|static-pie' || {
  echo "publish-fleet: $bin is not static" >&2
  exit 1
}
"$bin" capabilities | python3 -c '
import json, sys
d = json.load(sys.stdin)
sys.exit(0 if any(x["name"] == "bridge" and x["available"] for x in d["domains"]) else 1)' ||
  {
    echo "publish-fleet: build has no bridge verb" >&2
    exit 1
  }
cp "$bin" "$work/$ASSET"
sum=$(sha256sum "$work/$ASSET" | cut -d' ' -f1)
echo "$sum  $ASSET" >"$work/$ASSET.sha256"

if [ "$MODE" = "build-only" ]; then
  mkdir -p "$ASSET_DIR"
  cp "$work/$ASSET" "$ASSET_DIR/$ASSET"
  cp "$work/$ASSET.sha256" "$ASSET_DIR/$ASSET.sha256"
  echo "rev=$rev"
  echo "short=$short"
  echo "tag=$tag"
  echo "sha256=$sum"
  exit 0
fi

publish_from_dir "$work"
