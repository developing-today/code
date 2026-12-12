#!/usr/bin/env bash
# Usage: zerotier-identity-source.sh <sops-source-file> <existing-network-id-file> <generator-output-dir>
# Exact command line: three positional arguments; no flags or extras. This is
# invoked by the Clan zerotier-identity-user vars generator. It decrypts only
# the configured existing identity source and never generates a replacement.
set -euo pipefail

usage() {
  echo "usage: $0 <sops-source-file> <existing-network-id-file> <generator-output-dir>" >&2
  exit 2
}

[[ $# -eq 3 ]] || usage
source_file="$1"
network_id_file="$2"
output_dir="$3"
[[ -n "$source_file" && -n "$network_id_file" && -n "$output_dir" ]] || usage

fail() {
  echo "zerotier-identity-source: $1" >&2
  exit 1
}

[[ -f "$source_file" && -r "$source_file" ]] || fail "configured identity source is missing or unreadable"
[[ -f "$network_id_file" && -r "$network_id_file" ]] || fail "existing network ID is missing or unreadable"
[[ -d "$output_dir" && -w "$output_dir" ]] || fail "generator output directory is missing or unwritable"
command -v sops >/dev/null 2>&1 || fail "sops is unavailable; refusing to generate a replacement identity"

output_file="$output_dir/identity-secret"
tmp_file="$(mktemp "$output_dir/.identity-secret.tmp.XXXXXX")" || fail "could not create temporary output"
trap 'rm -f -- "$tmp_file"' EXIT

# Keep plaintext out of logs and preserve an existing output if decryption,
# validation, or pairing checks fail.
sops decrypt --extract '["data"]' --output-type binary "$source_file" >"$tmp_file" || fail "existing identity could not be decrypted"
[[ -s "$tmp_file" ]] || fail "existing identity source decrypted to an empty value"

identity_record=""
IFS= read -r identity_record <"$tmp_file" || true
[[ -n "$identity_record" ]] || fail "existing identity has no readable record"
[[ "$identity_record" == *:* ]] || fail "existing identity record has no controller ID prefix"
identity_prefix="${identity_record%%:*}"
network_id="$(<"$network_id_file")"
[[ "$identity_prefix" =~ ^[[:xdigit:]]{10}$ ]] || fail "existing identity has an invalid controller ID prefix"
[[ "$network_id" =~ ^[[:xdigit:]]{10,}$ ]] || fail "existing network ID is invalid"
[[ "${identity_prefix,,}" == "${network_id:0:10}" ]] || fail "existing identity does not match the controller prefix of the preserved network ID"

mv -f -- "$tmp_file" "$output_file"
trap - EXIT
