#!/usr/bin/env bash
# Compare the complete browser recording, in addition to the engine's final-state check.
# On Fleet, run bash pkgs/id/examples/flock-lab/check-recordings.sh with Cargo and Python 3.
# Replays `../flock-roc/migration.flock` across native/browser hosts; invokes no
# Wasm32 guest ABI exports (`../roc-web-wasm/ABI.md`, `../roc-world/ABI.md`) or
# native stdio callbacks (`../roc-stdio/platform.roc`) directly.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
cargo build --locked --release --bin id-flock
runner="${CARGO_TARGET_DIR:-target}/release/id-flock"
plan=../flock-roc/migration.flock
work=$(mktemp -d)
trap 'rm -f -- "$work"/*.bin; rmdir -- "$work"' EXIT

# Odd population and one complete cycle of the Roc policy.
birds=1025
ticks=256
opts=(--birds "$birds" --ticks "$ticks" --seed 7)
export RAYON_NUM_THREADS="${RAYON_NUM_THREADS:-2}"
"$runner" "${opts[@]}" --backend compare --plan "$plan"
"$runner" "${opts[@]}" --backend packed --plan "$plan" --record "$work/packed.bin"

# A matching sequence of empty or truncated files would also pass cmp.
python3 - "$work/packed.bin" "$birds" "$ticks" <<'PY'
from pathlib import Path
from struct import Struct
import sys

recording = Path(sys.argv[1]).read_bytes()
birds, ticks = map(int, sys.argv[2:])
header = Struct("<8sIII")
magic, count, frames, side = header.unpack_from(recording)
if (magic, count, frames) != (b"IDFLOCK1", birds, ticks) or not 0 < side <= 2**31:
    raise SystemExit("unexpected flight header")
body = memoryview(recording)[header.size:]
stride = 8 * birds
if len(body) != frames * stride:
    raise SystemExit("unexpected recording size")
if not all(0 <= coord < side for (coord,) in Struct("<i").iter_unpack(body)):
    raise SystemExit("coordinate outside the periodic grid")
if body[:stride] == body[stride:2 * stride]:
    raise SystemExit("the initial two frames did not move")
PY

compare_recording() {
  local file="$work/$1.bin"
  shift
  # Keep a real pipe here to exercise non-seekable stdin.
  # shellcheck disable=SC2002
  cat "$plan" | "$runner" "${opts[@]}" --plan - --record "$file" "$@"
  cmp "$work/packed.bin" "$file"
}

for backend in hecs bevy parallel; do
  compare_recording "$backend" --backend "$backend"
done
compare_recording handoff --backend bevy --switch 97:parallel

# Change one valid steering field to catch hosts that parse but ignore the policy.
awk 'NR == 1 { $6 = ($6 == 8 ? -8 : 8) } { print }' "$plan" |
  "$runner" "${opts[@]}" --backend packed --plan - --record "$work/changed.bin"
if cmp -s "$work/packed.bin" "$work/changed.bin"; then
  echo "changing wind at tick zero had no effect" >&2
  exit 1
elif [[ $? != 1 ]]; then
  echo "could not compare the changed recording" >&2
  exit 1
fi

# A truncated pipe must fail before any recording is created.
if message=$(head -n "$((ticks - 1))" "$plan" | "$runner" "${opts[@]}" --backend packed \
  --plan - --record "$work/short.bin" 2>&1); then
  echo "an incomplete policy was accepted" >&2
  exit 1
fi
if [[ $message != *"policy ended"* ]]; then
  echo "unexpected failure on short input: $message" >&2
  exit 1
fi
if [[ -e "$work/short.bin" ]]; then
  echo "an incomplete policy left a recording behind" >&2
  exit 1
fi
echo "Identical IDFLOCK1 recordings across four backends and a mid-flight switch."
