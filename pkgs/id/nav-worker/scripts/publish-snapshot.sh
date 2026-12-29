#!/usr/bin/env bash
# publish-snapshot.sh — publish an `id nav-export` snapshot envelope
# as the id-nav Worker's current snapshot (#32882, #34994).
#
# Argument contract (declared in full; anything else is a usage
# error, exit 2, before any subprocess runs):
#
#   publish-snapshot.sh --snapshot PATH [--bucket NAME] [--key KEY]
#                       [--dry-run]
#
#   --snapshot PATH   the envelope file `id nav-export --out` wrote
#                     (required; must exist and carry
#                     "snapshot_version": 1)
#   --bucket NAME     R2 bucket the Worker reads (default:
#                     id-nav-snapshots, the bucket the Worker binds)
#   --key KEY         object key (default: current.json, the key the
#                     Worker loads)
#   --dry-run         print the upload command instead of running it
#
# The upload is one `cf r2 objects put` (the Cloudflare CLI — the
# fleet's only Cloudflare tool; wrangler is banned, Drew 2026-12-28).
# cf talks to the remote account by default: there is no local-store
# mode to fall into, which removes the #35119 trap by construction.
# The caller supplies the credentials (CLOUDFLARE_API_TOKEN) — this
# script never reads or prints a credential.
set -euo pipefail

usage() {
  echo "usage: publish-snapshot.sh --snapshot PATH [--bucket NAME] [--key KEY] [--dry-run]" >&2
}

snapshot=""
bucket="id-nav-snapshots"
key="current.json"
dry_run=0

while [ $# -gt 0 ]; do
  case "$1" in
  --snapshot)
    [ $# -ge 2 ] || {
      echo "publish-snapshot: --snapshot needs a value" >&2
      usage
      exit 2
    }
    snapshot="$2"
    shift 2
    ;;
  --snapshot=*)
    snapshot="${1#--snapshot=}"
    shift
    ;;
  --bucket)
    [ $# -ge 2 ] || {
      echo "publish-snapshot: --bucket needs a value" >&2
      usage
      exit 2
    }
    bucket="$2"
    shift 2
    ;;
  --bucket=*)
    bucket="${1#--bucket=}"
    shift
    ;;
  --key)
    [ $# -ge 2 ] || {
      echo "publish-snapshot: --key needs a value" >&2
      usage
      exit 2
    }
    key="$2"
    shift 2
    ;;
  --key=*)
    key="${1#--key=}"
    shift
    ;;
  --dry-run)
    dry_run=1
    shift
    ;;
  *)
    echo "publish-snapshot: unaccounted argument: $1" >&2
    usage
    exit 2
    ;;
  esac
done

if [ -z "$snapshot" ]; then
  echo "publish-snapshot: --snapshot is required" >&2
  usage
  exit 2
fi
if [ ! -f "$snapshot" ]; then
  echo "publish-snapshot: snapshot file not found: $snapshot" >&2
  exit 1
fi
if ! grep -q '"snapshot_version"[[:space:]]*:[[:space:]]*1' "$snapshot"; then
  echo "publish-snapshot: $snapshot is not a version-1 snapshot envelope" >&2
  exit 1
fi
if ! command -v cf >/dev/null 2>&1; then
  echo "publish-snapshot: cf (the Cloudflare CLI) is not on PATH" >&2
  exit 1
fi

if [ "$dry_run" -eq 1 ]; then
  echo "cf r2 objects put $key --bucket-name $bucket --file $snapshot --content-type application/json"
  exit 0
fi

cf r2 objects put "$key" --bucket-name "$bucket" --file "$snapshot" --content-type application/json
echo "published $snapshot to r2://$bucket/$key"
