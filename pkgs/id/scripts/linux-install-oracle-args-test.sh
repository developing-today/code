#!/usr/bin/env bash
# Regression test for linux-install-oracle.sh (#23089): the argument
# contract, the manifest guard and the pack half, on dummy files only.
# Bad arguments exit 2 before any tool runs; a manifest with a forged
# or extra line fails closed; pack refuses a non-store path and an
# OUTDIR that already holds files.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/linux-install-oracle.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "linux-install-oracle-args-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "linux-install-oracle-args-test: FAIL: $1" >&2
  exit 1
}

# Stub nix-store and the id binary path so a broken guard shows up as a
# trace line instead of real work.
mkdir -p "$tmp/bin"
cat >"$tmp/bin/nix-store" <<'SH'
#!/usr/bin/env bash
echo "nix-store-ran" >>"$TRACE"
exit 0
SH
chmod +x "$tmp/bin/nix-store"
export TRACE="$tmp/trace"
PATH="$tmp/bin:$PATH"

expect_status() {
  local want="$1" desc="$2"
  shift 2
  local got=0
  bash "$script" "$@" >"$tmp/out" 2>&1 || got=$?
  [ "$got" = "$want" ] || {
    cat "$tmp/out" >&2
    fail "$desc: exit $got, want $want"
  }
}

sha40="$(printf 'a%.0s' {1..40})"
hash32="$(printf 'b%.0s' {1..32})"
sha64="$(printf 'c%.0s' {1..64})"
store="/nix/store/$hash32-id-web-0.1.0"
printf "\0asm" >"$tmp/w.wasm"

expect_status 0 "--help" --help
grep -q "clean-distro Linux installation oracle" "$tmp/out" || fail "--help prints the header"

expect_status 2 "no mode"
expect_status 2 "unknown mode" install
expect_status 2 "unknown flag" check --manifest x --frobnicate
expect_status 2 "missing value" check --manifest
expect_status 2 "empty value" check --manifest=
expect_status 2 "pack flag on check" check --manifest x --rev "$sha40"
expect_status 2 "check flag on pack" pack --manifest x
expect_status 2 "extra positional on check" check --manifest x extra
expect_status 2 "pack without store path" pack --module "$tmp/w.wasm" --rev "$sha40" "$tmp/out1"
expect_status 2 "pack without rev" pack --module "$tmp/w.wasm" --store-path "$store" "$tmp/out1"
expect_status 2 "pack without outdir" pack --module "$tmp/w.wasm" --store-path "$store" --rev "$sha40"
expect_status 2 "pack without module" pack --store-path "$store" --rev "$sha40" "$tmp/out1"
expect_status 2 "pack two outdirs" pack --module "$tmp/w.wasm" --store-path "$store" --rev "$sha40" a b
expect_status 2 "pack bad store path" pack --module "$tmp/w.wasm" --store-path /usr/bin --rev "$sha40" "$tmp/out1"
expect_status 2 "pack store path with ..'" pack --module "$tmp/w.wasm" --store-path "/nix/store/$hash32-x/../../etc" --rev "$sha40" "$tmp/out1"
expect_status 2 "pack short rev" pack --module "$tmp/w.wasm" --store-path "$store" --rev abc "$tmp/out1"
mkdir -p "$tmp/full" && touch "$tmp/full/keep"
expect_status 2 "pack into a non-empty outdir" pack --module "$tmp/w.wasm" --store-path "$store" --rev "$sha40" "$tmp/full"
expect_status 1 "pack with no binary" pack --module "$tmp/w.wasm" --store-path "$store" --rev "$sha40" "$tmp/out1"
expect_status 2 "check port zero" check --manifest x --port 0
expect_status 2 "check port too large" check --manifest x --port 70000
expect_status 2 "check timeout not a number" check --manifest x --timeout soon
expect_status 2 "check missing manifest file" check --manifest "$tmp/absent"
[ ! -e "$TRACE" ] || fail "a rejected call ran nix-store"

manifest() {
  printf 'rev=%s\nstore_path=%s\nid_sha256=%s\nmodule_sha256=%s\nmodule_blake3=%s\n' "$1" "$2" "$3" "${4:-$sha64}" "${5:-$sha64}" >"$tmp/m.txt"
}
manifest "$sha40" "$store" "$sha64"
printf 'evil=1\n' >>"$tmp/m.txt"
expect_status 1 "manifest with an extra key" check --manifest "$tmp/m.txt"
manifest "${sha40}0" "$store" "$sha64"
expect_status 1 "manifest with a bad rev" check --manifest "$tmp/m.txt"
grep -q 'ORACLE verdict=FAIL .* step=manifest reason=bad-rev' "$tmp/out" || fail "bad rev names the step"
manifest "$sha40" "/tmp/$hash32-id" "$sha64"
expect_status 1 "manifest with a bad store path" check --manifest "$tmp/m.txt"
grep -q 'reason=bad-store-path' "$tmp/out" || fail "bad store path names the reason"
manifest "$sha40" "$store" "xyz"
expect_status 1 "manifest with a bad sha" check --manifest "$tmp/m.txt"
grep -q 'reason=bad-sha' "$tmp/out" || fail "bad sha names the reason"
manifest "$sha40" "$store" "$sha64" "nope"
expect_status 1 "manifest with a bad module sha" check --manifest "$tmp/m.txt"
grep -q 'reason=bad-module-sha' "$tmp/out" || fail "bad module sha names the reason"
manifest "$sha40" "$store" "$sha64" "$sha64" "nope"
expect_status 1 "manifest with a bad module hash" check --manifest "$tmp/m.txt"
grep -q 'reason=bad-module-hash' "$tmp/out" || fail "bad module hash names the reason"

echo "linux-install-oracle-args-test: ok"
