#!/usr/bin/env bash
# Build and run the notes-wall App development tutorial end to end.
#
#   1. roc test   — the pure package's expects (plus the shared library's)
#   2. build      — program/ (roc-world wasm), web/ (roc-web-wasm), stdio/ (x64musl)
#   3. validate   — sidecar specializations.toml against app.toml + cap catalogue
#   4. run        — verify.mjs drives stdio, web wasm and a live `id serve`
#                   (HTTP, Gemini, telnet line mode) on loopback ephemeral ports
#
# Needs: roc (pinned, see ../../roc-toolchain.sh), zig, wasm-opt, wasm-tools,
# node, python3 >= 3.11, and an existing `id` binary with the protocol shells
# (ID_BIN, default pkgs/id/target/debug/id). Build outputs are
# gitignored (*.wasm, *-stdio) and never committed.
#
# ABI reference: verifies all three Roc platform targets — `./program/build.sh`
# (`../../roc-world/ABI.md`, Plaza ABI v1), `./web/build.sh`
# (`../../roc-web-wasm/ABI.md`, Web Wasm ABI v1), and `./stdio/build.sh`
# (`../../roc-stdio/platform.roc`, native `x64musl` 3-callback stdio ABI).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"

echo "== 1/4 roc test core/main.roc"
"$ROC" test core/main.roc

echo "== 2/4 build the three platform shims"
bash program/build.sh
bash web/build.sh
bash stdio/build.sh

echo "== 3/4 validate specializations.toml"
python3 -B verify_specializations.py

echo "== 4/4 run on terminal, web, HTTP, Gemini and telnet"
node verify.mjs
