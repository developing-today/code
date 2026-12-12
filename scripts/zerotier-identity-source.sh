#!/usr/bin/env bash
# Usage: zerotier-identity-source.sh <sops-source-file> <generator-output-dir>
# Exact command line: two positional arguments; no flags or extras. This is
# invoked by the Clan zerotier-identity-user vars generator. It decrypts only
# the configured existing identity source and never generates a replacement.
set -euo pipefail

usage() {
  echo "usage: $0 <sops-source-file> <generator-output-dir>" >&2
  exit 2
}

[[ $# -eq 2 ]] || usage
source_file="$1"
output_dir="$2"
[[ -n "$source_file" && -n "$output_dir" ]] || usage

fail() {
  echo "zerotier-identity-source: $1" >&2
  exit 1
}

[[ -f "$source_file" && -r "$source_file" ]] || fail "configured identity source is missing or unreadable"
[[ -d "$output_dir" && -w "$output_dir" ]] || fail "generator output directory is missing or unwritable"
command -v sops >/dev/null 2>&1 || fail "sops is unavailable; refusing to generate a replacement identity"

output_file="$output_dir/identity-secret"
tmp_file="$(mktemp "$output_dir/.identity-secret.tmp.XXXXXX")" || fail "could not create temporary output"
trap 'rm -f -- "$tmp_file"' EXIT

# Keep plaintext out of logs and preserve an existing output if decryption
# fails or returns an empty value.
sops decrypt --extract '["data"]' --output-type binary "$source_file" >"$tmp_file" || fail "existing identity could not be decrypted"
[[ -s "$tmp_file" ]] || fail "existing identity source decrypted to an empty value"
mv -f -- "$tmp_file" "$output_file"
trap - EXIT
