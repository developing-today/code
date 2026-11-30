#!/bin/bash
set -o pipefail
runuser -u vscode -- env HOME=/home/vscode bash -lc 'git config --global --add safe.directory "$PWD" && cd pkgs/id && CARGO_TARGET_DIR=/tmp/id-target-fd nix --extra-experimental-features "nix-command flakes" develop --command cargo nextest run --all-features -p id-cli bench_fold_128_temp --no-capture 2>&1 | tail -20'
