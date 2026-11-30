#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
ROOT=$(pwd)
echo PROBE_IDP_START root=$ROOT
nix --extra-experimental-features "nix-command flakes" build --impure --no-link --print-build-logs --expr "let f = builtins.getFlake \"$ROOT\"; pkgs = import f.inputs.nixpkgs { system = builtins.currentSystem; }; in pkgs.callPackage $ROOT/pkgs/idp-provider { }"
echo PROBE_IDP_OK
