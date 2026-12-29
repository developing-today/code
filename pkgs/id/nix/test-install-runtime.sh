#!/usr/bin/env bash
# Oracle: the pinned Linux cargoInstallHook ships only top-level executables
# and native libraries. Rust metadata and intermediate files stay private.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/install-runtime.sh"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"
export idCargoTarget=x86_64-unknown-linux-gnu
export cargoBuildType=release
out="$scratch/out"
dir=target/$idCargoTarget/$cargoBuildType
mkdir -p "$dir/deps" "$dir/build" "$dir/incremental"
touch "$dir"/{id,id.d,libid.rlib,libid.a,libid.so,libid.so.1.2,libid.dylib,deps/hidden}
chmod +x "$dir"/{id,libid.so,deps/hidden}
runHook() { echo "$1" >>hooks; }
# shellcheck source=/dev/null
source "$script"
[[ $(cat hooks) == $'preInstall\npostInstall' ]]
[[ -x $out/bin/id && ! -e $dir-tmp ]]
[[ $(find "$out" -type f -printf '%P\n' | LC_ALL=C sort) == $'bin/id\nlib/libid.a\nlib/libid.dylib\nlib/libid.so\nlib/libid.so.1.2' ]]
echo "Linux ID runtime install passed"
