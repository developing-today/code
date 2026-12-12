#!/usr/bin/env bash
# Contract test: whole command line is accounted for before any diff.
set -uo pipefail
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fail=0
expect() { # $1 label, $2 want-exit, rest args
  label="$1"; want="$2"; shift 2
  bash "$dir/check-nix-dep-gate.sh" "$@" >/dev/null 2>&1
  got=$?
  if [[ $got -ne $want ]]; then
    echo "FAIL: $label want exit $want got $got" >&2
    fail=1
  else
    echo "ok - $label"
  fi
}
expect 'help alone' 0 --help
expect 'help with bogus' 2 --help --bogus
expect 'list alone' 0 --list
expect 'list with base' 2 --list --base whatever
expect 'duplicate base' 2 --base a --base b
expect 'duplicate head equals form' 2 --head=a --head=b
expect 'duplicate repo mixed forms' 2 --repo /tmp --repo=/tmp
expect 'option-like base value' 2 --base --head
expect 'option-like repo value' 2 --repo=--bogus
expect 'unknown option' 2 --bogus
exit "$fail"
