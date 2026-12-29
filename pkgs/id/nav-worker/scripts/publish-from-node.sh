#!/usr/bin/env bash
# publish-from-node.sh — export this node's nav snapshot and publish
# it as the id-nav Worker's current snapshot (#32882, #34996).
#
# The running `id serve` holds its event store open, and a store
# refuses a second opener, so the export never touches the live store:
# the store directory and the node key file are copied into a scratch
# data directory (a crash-consistent copy — the store's on-disk format
# is copy-on-write transactional, so a file copy opens at the last
# committed transaction), `id nav-export` runs against the copy, and
# the envelope is handed to publish-snapshot.sh beside this script.
#
# Argument contract (declared in full; anything else is a usage
# error, exit 2, before any subprocess runs):
#
#   publish-from-node.sh --id-bin PATH --data-dir PATH
#                        [--work-dir PATH] [--dry-run]
#
#   --id-bin PATH    an `id` binary that carries nav-export
#                    (required; must be executable)
#   --data-dir PATH  the node's data directory: the one holding
#                    `events/` and `.iroh-key` (required; read, never
#                    written)
#   --work-dir PATH  scratch directory for the store copy and the
#                    exported envelope (default: a mktemp directory,
#                    removed on exit; a given directory is kept)
#   --dry-run        print the export and upload commands instead of
#                    running them; still validates every input
#
# The caller supplies the upload credentials (the cf CLI's
# environment) exactly as publish-snapshot.sh declares; this script
# never reads or prints a credential.
set -euo pipefail

usage() {
  echo "usage: publish-from-node.sh --id-bin PATH --data-dir PATH [--work-dir PATH] [--dry-run]" >&2
}

id_bin=""
data_dir=""
work_dir=""
dry_run=0

while [ $# -gt 0 ]; do
  case "$1" in
  --id-bin)
    [ $# -ge 2 ] || {
      echo "publish-from-node: --id-bin needs a value" >&2
      usage
      exit 2
    }
    id_bin="$2"
    shift 2
    ;;
  --id-bin=*)
    id_bin="${1#--id-bin=}"
    shift
    ;;
  --data-dir)
    [ $# -ge 2 ] || {
      echo "publish-from-node: --data-dir needs a value" >&2
      usage
      exit 2
    }
    data_dir="$2"
    shift 2
    ;;
  --data-dir=*)
    data_dir="${1#--data-dir=}"
    shift
    ;;
  --work-dir)
    [ $# -ge 2 ] || {
      echo "publish-from-node: --work-dir needs a value" >&2
      usage
      exit 2
    }
    work_dir="$2"
    shift 2
    ;;
  --work-dir=*)
    work_dir="${1#--work-dir=}"
    shift
    ;;
  --dry-run)
    dry_run=1
    shift
    ;;
  *)
    echo "publish-from-node: unaccounted argument: $1" >&2
    usage
    exit 2
    ;;
  esac
done

[ -n "$id_bin" ] || {
  echo "publish-from-node: --id-bin is required" >&2
  usage
  exit 2
}
[ -n "$data_dir" ] || {
  echo "publish-from-node: --data-dir is required" >&2
  usage
  exit 2
}
[ -x "$id_bin" ] || {
  echo "publish-from-node: id binary is not executable: $id_bin" >&2
  exit 2
}
[ -d "$data_dir/events" ] || {
  echo "publish-from-node: no events store under data dir: $data_dir/events" >&2
  exit 2
}
[ -f "$data_dir/.iroh-key" ] || {
  echo "publish-from-node: no node key file in data dir: $data_dir/.iroh-key" >&2
  exit 2
}

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
publisher="$script_dir/publish-snapshot.sh"
[ -f "$publisher" ] || {
  echo "publish-from-node: publish-snapshot.sh missing beside this script: $publisher" >&2
  exit 2
}

keep_work=1
if [ -z "$work_dir" ]; then
  work_dir="$(mktemp -d)"
  keep_work=0
fi
mkdir -p "$work_dir/copy"
cleanup() {
  if [ "$keep_work" -eq 0 ]; then
    rm -rf "$work_dir"
  fi
}
trap cleanup EXIT

snapshot="$work_dir/snapshot.json"

if [ "$dry_run" -eq 1 ]; then
  echo "cp -a $data_dir/events $data_dir/.iroh-key $work_dir/copy/"
  echo "$id_bin --data-dir $work_dir/copy nav-export --out $snapshot"
  echo "$publisher --snapshot $snapshot --dry-run"
  exit 0
fi

cp -a "$data_dir/events" "$data_dir/.iroh-key" "$work_dir/copy/"
"$id_bin" --data-dir "$work_dir/copy" nav-export --out "$snapshot"
"$publisher" --snapshot "$snapshot"
echo "publish-from-node: published $(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["exported_at"])' "$snapshot")"
