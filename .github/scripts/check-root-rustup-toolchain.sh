#!/usr/bin/env bash
# Verify the root rust-toolchain.toml pin governs the ID rustup environment.
# Invocation contract: no arguments, or exactly --root DIR for fixture tests.
set -euo pipefail

usage() {
  echo "usage: check-root-rustup-toolchain.sh [--root DIR]" >&2
}

ROOT=""
if [ "$#" -eq 0 ]; then
  script_path="$(readlink -f -- "${BASH_SOURCE[0]}")" || script_path=""
  if [ -z "$script_path" ] || [ ! -f "$script_path" ]; then
    echo "check-root-rustup-toolchain: usage error: cannot resolve script path" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd -P)"
elif [ "$#" -eq 2 ] && [ "$1" = "--root" ] && [ -n "$2" ] && [ -d "$2" ]; then
  ROOT="$(cd "$2" && pwd -P)"
else
  usage
  exit 2
fi

ID_DIR="$ROOT/pkgs/id"
ROOT_PIN="$ROOT/rust-toolchain.toml"
ID_PIN="$ID_DIR/rust-toolchain.toml"

show_rustup() {
  echo "rustup show (effective toolchain diagnostic):" >&2
  if ! command -v rustup >/dev/null 2>&1; then
    echo "rustup: command not found" >&2
    return
  fi
  if [ -d "$ID_DIR" ]; then
    (cd "$ID_DIR" && rustup show) >&2 || true
  else
    rustup show >&2 || true
  fi
}

fail() {
  echo "check-root-rustup-toolchain: $*" >&2
  show_rustup
  exit 1
}

if [ -n "${RUSTUP_TOOLCHAIN+x}" ]; then
  fail "RUSTUP_TOOLCHAIN must be unset when pkgs/id is governed by rust-toolchain.toml"
fi
if [ ! -f "$ROOT_PIN" ] || [ ! -f "$ID_PIN" ]; then
  fail "root and pkgs/id rust-toolchain.toml files are required"
fi

root_pin_real="$(readlink -f -- "$ROOT_PIN")" || fail "cannot resolve root rust-toolchain.toml"
id_pin_real="$(readlink -f -- "$ID_PIN")" || fail "cannot resolve pkgs/id/rust-toolchain.toml"
if [ "$root_pin_real" != "$id_pin_real" ]; then
  fail "root rust-toolchain.toml must resolve to pkgs/id/rust-toolchain.toml"
fi

expected_channel="$(
  python3 -I - "$ID_PIN" 2>&1 <<'PY'
import sys
import tomllib

try:
    with open(sys.argv[1], "rb") as stream:
        value = tomllib.load(stream).get("toolchain", {}).get("channel")
except Exception as exc:
    print(f"cannot parse toolchain TOML: {exc}", file=sys.stderr)
    raise SystemExit(1)
if not isinstance(value, str) or not value.strip():
    print("toolchain.channel must be a non-empty string", file=sys.stderr)
    raise SystemExit(1)
print(value.strip())
PY
)" || fail "cannot read channel from pkgs/id/rust-toolchain.toml: $expected_channel"

active_raw="$(cd "$ID_DIR" && rustup show active-toolchain 2>&1)" || fail "rustup show active-toolchain failed: $active_raw"
# rustup may precede the answer with `info:` notice lines (a channel
# sync on first use in the directory lands in the same capture); the
# answer is the line carrying the selection reason in parentheses.
# Taking the first token of the whole capture instead parses `info:`
# as the toolchain name and fails a correct environment (#25915).
active_line="$(printf '%s\n' "$active_raw" | grep -E '^[^ ]+ \((overridden by|directory override for|default)' | head -n 1 || true)"
if [ -z "$active_line" ]; then
  fail "no active toolchain line in rustup show active-toolchain output: $active_raw"
fi
case "$active_line" in
*"(directory override for "*)
  fail "a rustup directory override is active: $active_line"
  ;;
esac

active_name="${active_line%% *}"
case "$active_name" in
"$expected_channel" | "${expected_channel}-"*) ;;
*) fail "active toolchain '$active_name' differs from TOML channel '$expected_channel'" ;;
esac
case "$active_line" in
*"(overridden by '$id_pin_real')"*) ;;
*) fail "active toolchain is not selected from pkgs/id/rust-toolchain.toml: $active_line" ;;
esac

printf 'check-root-rustup-toolchain: active toolchain matches %s\n' "$id_pin_real"
(cd "$ID_DIR" && rustup show)
