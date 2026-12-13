#!/usr/bin/env bash
# Usage: bash snapshot.sh SNAPSHOT_DIR. Requires curl, jq, gzip and sha256sum.
set -euo pipefail
if [[ $# != 1 || -z ${1:-} || $1 == -* ]]; then
  echo 'Usage: bash snapshot.sh SNAPSHOT_DIR' >&2
  exit 2
fi
mkdir -p "$1"
cd "$1"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
rev=3694c6879e487c108f55677be7dd2ca75b07cc3b
fetch_metadata(){ curl --compressed --retry 2 --max-time 360 -fsSL "$1"; }
fetch_metadata "https://raw.githubusercontent.com/shorepine/kenney/$rev/index.tsv" > "$tmp/index.tsv"
fetch_metadata "https://api.github.com/repos/shorepine/kenney/git/trees/$rev?recursive=1" |
  jq -er 'if .truncated then error("incomplete metadata") else .tree[]|select(.type=="blob")|select(.path|test("^(2d|icons|ui)/.*\\.png$")) |[.path,.sha]|@tsv end' > "$tmp/hashes.tsv"
(
  cd "$tmp"
  sha256sum -c <<'PIN'
db1dc1ffef341813e2eb7103e4276f3d1d4a7d3ea0c0207036230031cac33fb6  index.tsv
c63aa09af0e98c66ba7f4108b953295071835b2781f65e7e536b35becd45e533  hashes.tsv
PIN
  gzip -n -6 index.tsv hashes.tsv
)
mv "$tmp/index.tsv.gz" "$tmp/hashes.tsv.gz" .
