#!/usr/bin/env bash
# Cross-host ABI v1 verification for `flock-roc`: runs `roc test core/main.roc`,
# builds the native `x64musl` stdio guest (`build.sh` -> `main.roc` against
# `../roc-stdio/platform.roc`) and checks 256/512-tick traces against
# `migration.flock`, then builds the `roc-web-wasm` host
# (`../roc-web-wasm/build-host.sh`) and import-free `wasm32` guest
# (`web/main.roc` against `../roc-web-wasm/platform.roc`, implementing
# `../roc-web-wasm/ABI.md` with `--wasm-memory=8454144`), validates the Wasm
# binary, and runs `verify.test.mjs` for cross-host ABI v1 parity.
# Usage: bash verify.sh (no arguments)
set -euo pipefail
if (( $# )); then
    echo 'usage: bash verify.sh' >&2
    exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
source ../roc-toolchain.sh
"$ID_ROC_BIN" test core/main.roc
bash build.sh

python3 -I - <<'PY'
from pathlib import Path
import subprocess

def replay(commands):
    return subprocess.run(["./flock-stdio"], input=commands, stdout=subprocess.PIPE,
                          check=True, timeout=10).stdout

expected = Path("migration.flock").read_bytes()
actual = replay(b"step\n" * 255)
if actual != expected:
    raise SystemExit(f"unexpected migration trace {actual[:120]!r}")
rows = actual.splitlines()
assert len(rows) == 256
for tick, row in enumerate(rows):
    tag, index, *fields = row.split(b" ")
    assert tag == b"FLOCK1" and int(index) == tick
    gains = list(map(int, fields[:3]))
    wind = list(map(int, fields[3:]))
    assert len(gains) == 3 and all(0 <= g <= 16 for g in gains)
    assert len(wind) == 2 and all(-8 <= w <= 8 for w in wind)
    assert gains[0] + gains[2] == 16

cycles = replay(b"step\n" * 511).splitlines()
assert len(cycles) == 512
for tick, row in enumerate(cycles):
    tag, index, values = row.split(b" ", 2)
    assert tag == b"FLOCK1" and int(index) == tick
    assert values == rows[tick % 256].split(b" ", 2)[2]

overrides = replay(b"glide\r\nstep\nregroup\nscatter\nmigrate").splitlines()
assert overrides == [
    rows[0], b"FLOCK1 1 0 0 0 0 0", b"FLOCK1 2 0 0 0 0 0",
    b"FLOCK1 3 16 12 4 0 0", b"FLOCK1 4 0 0 16 -8 0", rows[5],
], overrides
print("PASS: compiled Roc guest, byte-exact 256-tick migration, two cycles, live mode changes")
PY

bash ../roc-web-wasm/build-host.sh
"$ID_ROC_BIN" build web/main.roc --target=wasm32 --wasm-memory=8454144 --output=web/flock.wasm
wasm-tools validate web/flock.wasm
node verify.test.mjs
