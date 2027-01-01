#!/usr/bin/env bash
# CI step. Usage: bash id-native-linker.sh (no arguments).
# Select only the native Linux target. Preserve all other target flags.
set -euo pipefail
if (($#)); then
  printf 'id-native-linker.sh: unexpected argument: %q\n' "$1" >&2
  exit 2
fi

host=$(rustc -vV | sed -n 's/^host: //p')
case "$host" in
x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu) ;;
*)
  echo "unsupported native linker host: $host" >&2
  exit 1
  ;;
esac
# Prefer the runner toolchain. Rust also ships an LLD driver with rustc.
lld=$(command -v ld.lld || true)
if [[ -z $lld ]]; then
  lld="$(rustc --print sysroot)/lib/rustlib/$host/bin/gcc-ld/ld.lld"
fi
"$lld" --version
dir="$RUNNER_TEMP/id-native-linker"
mkdir -p "$dir"
ln -s "$lld" "$dir/ld.lld"
# Exercise the actual compiler driver before restoring a large Cargo cache.
printf 'int main(void) {return 0;}\n' | cc "-B$dir" -fuse-ld=lld -x c - -o "$dir/probe"
"$dir/probe"
key="CARGO_TARGET_${host^^}_RUSTFLAGS"
key=${key//-/_}
printf '%s=%s-C link-arg=-B%s -C link-arg=-fuse-ld=lld\n' \
  "$key" "${!key:+${!key} }" "$dir" >>"$GITHUB_ENV"
