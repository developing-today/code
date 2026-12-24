#!/usr/bin/env bash
# Run through Fleet, using the ID dev shell's Rust compiler.
# Pure-Rust simulator test runner for `lib.rs`; invokes no Wasm guest ABI
# exports (see `../roc-world/ABI.md` for the Plaza guest ABI v1 contract).
set -euo pipefail

if (( $# > 1 )) || { (( $# == 1 )) && [[ ! $1 =~ ^[[:alpha:]_][[:alnum:]_]*(::[[:alpha:]_][[:alnum:]_]*)+$ ]]; }; then
  printf 'Usage: %s [module::test_name]\n' "$0" >&2
  exit 2
fi

source_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/id-netsim-tests.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
test_binary="$scratch/netsim-tests"

rustc --version
rustc --edition=2024 --test "$source_dir/lib.rs" -o "$test_binary"
if (( $# == 1 )); then
  # libtest itself succeeds when an exact filter matches nothing.
  listing=$("$test_binary" --list --exact "$1")
  if ! grep -Fxq "$1: test" <<< "$listing"; then
    printf 'No simulator test named %s\n' "$1" >&2
    exit 2
  fi
  "$test_binary" --color never --exact "$1"
else
  "$test_binary" --color never
fi
