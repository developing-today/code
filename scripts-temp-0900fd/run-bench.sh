#!/bin/bash
set -o pipefail
runuser -u vscode -- env HOME=/home/vscode CARGO_HOME=/tmp/id-cargo-fd bash -lc 'git config --global --add safe.directory "$PWD" && cd pkgs/id && CARGO_TARGET_DIR=/tmp/id-target-fd nix --extra-experimental-features "nix-command flakes" develop --command cargo nextest run --all-features -p id-cli bench_fold_128_temp --no-capture > /tmp/bench-fd.log 2>&1; ec=$?; tail -25 /tmp/bench-fd.log; echo INNER_EXIT=$ec; exit $ec'
