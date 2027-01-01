#!/usr/bin/env bash
# Run one COUNT-th slice of the integration tests (sandbox-safe: excludes
# serve_tests requiring network). Usage: test-shard-sandbox.sh SHARD COUNT
#
# Assign heavier targets first, charging for both source size and the
# fixed cost of linking each executable. All workers compute the same plan
# from the checked-out tree. Bins and docs run once each on separate shards
# where possible. Lib unit tests stay in test-unit (#869).
set -euo pipefail

usage() {
  printf 'usage: %s SHARD COUNT\n' "$(basename "$0")" >&2
}

invalid() {
  printf '%s: %s\n' "$(basename "$0")" "$1" >&2
  usage
  exit 2
}

if [[ $# -ne 2 ]]; then
  invalid 'expected exactly two arguments'
fi

decimal_in_bash_range() {
  local value="$1"
  # Normalize leading zeroes before arithmetic so decimal values such as 08
  # are not interpreted as octal by Bash.
  while [[ ${#value} -gt 1 ]] && [[ ${value:0:1} == 0 ]]; do
    value="${value#0}"
  done
  if [[ ${#value} -gt 19 ]]; then
    return 1
  fi
  if [[ ${#value} -eq 19 ]]; then
    # Compare bounded chunks so the signed-integer limit check itself cannot
    # overflow Bash arithmetic.
    local high="${value:0:9}"
    local low="${value:9}"
    if ((10#${high} > 922337203)); then
      return 1
    fi
    if ((10#${high} == 922337203)) && ((10#${low} > 6854775807)); then
      return 1
    fi
  fi
  printf '%s' "${value}"
}

[[ $1 =~ ^[0-9]+$ ]] || invalid 'SHARD must be a non-negative decimal integer'
[[ $2 =~ ^[0-9]+$ ]] || invalid 'COUNT must be a positive decimal integer'
shard="$(decimal_in_bash_range "$1")" || invalid 'SHARD exceeds the supported integer range'
count="$(decimal_in_bash_range "$2")" || invalid 'COUNT exceeds the supported integer range'

((10#${count} > 0)) || invalid 'COUNT must be greater than zero'
((10#${shard} < 10#${count})) || invalid 'SHARD must be less than COUNT'
shard=$((10#${shard}))
count=$((10#${count}))

targets=()
shopt -s nullglob
for f in tests/*.rs; do
  # Boundary (#23834): a symlinked entry silently imports a target
  # from outside the tree; refuse it by name before cargo runs.
  if [[ -L $f ]]; then
    printf '%s: symlinked test target entry: %s\n' "$(basename "$0")" "$f" >&2
    exit 1
  fi
  targets+=("$(basename "$f" .rs)")
done
for d in tests/*/; do
  if [ -f "$d/main.rs" ]; then
    if [[ -L ${d%/} || -L "$d/main.rs" ]]; then
      printf '%s: symlinked test target entry: %s\n' "$(basename "$0")" "$d" >&2
      exit 1
    fi
    targets+=("$(basename "$d")")
  fi
done
# Boundary (#23834): target names are dealt through a newline-joined
# sort, so a name carrying a newline/control character (or any
# character outside the cargo target charset) splits into forged
# targets that break the exactly-one-shard partition. Refuse any
# name cargo itself would not accept as a target name.
for target in "${targets[@]}"; do
  if [[ ! $target =~ ^[A-Za-z0-9_-]+$ ]]; then
    printf '%s: invalid test target name: %q\n' "$(basename "$0")" "$target" >&2
    exit 1
  fi
done
if ((${#targets[@]} == 0)); then
  # An empty target set (no tests/*.rs under the caller's CWD) must
  # refuse before cargo, like an empty selection below. Sorting via
  # printf would otherwise turn the empty array into one empty-string
  # target and invoke cargo with a bogus empty --test argument.
  printf '%s: no test targets found under tests/ (shard %s/%s)\n' \
    "$(basename "$0")" "${shard}" "${count}" >&2
  exit 1
fi
mapfile -t targets < <(printf '%s\n' "${targets[@]}" | sort)
# Boundary (#23834): tests/foo.rs plus tests/foo/main.rs yield the
# same target twice; dealing both breaks the partition (the target
# runs twice, another slot is consumed). Refuse duplicates.
for ((i = 1; i < ${#targets[@]}; i++)); do
  if [[ ${targets[i]} == "${targets[i - 1]}" ]]; then
    printf '%s: duplicate test target: %s\n' "$(basename "$0")" "${targets[i]}" >&2
    exit 1
  fi
done

# Keep one link unit free on each auxiliary shard. When COUNT exceeds
# the target set, keep the auxiliary work on the first nonempty shard.
docs_shard=0
if ((count <= ${#targets[@]})); then docs_shard=$((count - 1)); fi

# Use the source as a stable estimate, not a claim about elapsed seconds.
# We log timings below for comparing future runs. Bound the heap by actual
# target count even when COUNT is the largest supported signed integer.
assigned="$(
  python3 -I - "$shard" "$count" "$docs_shard" "${targets[@]}" <<'PY'
import heapq
import sys
from pathlib import Path

shard, count, docs = map(int, sys.argv[1:4])
names = sys.argv[4:]
lanes = min(count, len(names))
unit = 16 * 1024
load = [0] * lanes
if len(names) >= count + 2:
    load[0] += unit
    load[docs] += unit
queue = [(cost, n) for n, cost in enumerate(load)]
heapq.heapify(queue)


def weight(name):
    path = Path("tests") / (name + ".rs")
    if not path.is_file():
        path = Path("tests") / name / "main.rs"
    return unit + path.stat().st_size


selected = []
for cost, name in sorted((-weight(name), name) for name in names):
    used, owner = heapq.heappop(queue)
    heapq.heappush(queue, (used - cost, owner))
    if owner == shard:
        selected.append(name)
for name in sorted(selected):
    print(name)
PY
)"
args=()
while IFS= read -r target; do
  # --test=<name> preserves dash-prefixed targets as names.
  if [[ -n $target ]]; then args+=("--test=$target"); fi
done <<<"$assigned"

if ((${#args[@]} == 0)); then
  printf '%s: no test targets selected for shard %s/%s\n' \
    "$(basename "$0")" "${shard}" "${count}" >&2
  exit 1
fi

echo "test-shard-sandbox $shard/$count targets: ${args[*]}"
# #29822: one Nix shard links nearly 190 executables. Keeping all of
# them until nextest starts exhausted the runner while another check
# was linking. Reuse dependencies in a private build directory and
# retire only the test executables after each batch.
shard_status=0
batch_size=16
if [[ -n ${NIX_BUILD_TOP:-} ]] && ((${#args[@]} > batch_size)); then
  if [[ -n ${CARGO_TARGET_DIR:-} && -d ${CARGO_TARGET_DIR} ]]; then
    target_dir="$CARGO_TARGET_DIR"
  else
    target_dir="$(mktemp -d "$NIX_BUILD_TOP/id-shard.XXXXXXXX")"
    [[ -n $target_dir && -d $target_dir ]] || exit 1
    export CARGO_TARGET_DIR="$target_dir"
  fi
  for ((start = 0; start < ${#args[@]}; start += batch_size)); do
    batch=("${args[@]:start:batch_size}")
    batch_start=$SECONDS
    echo "Running shard $shard/$count batch $((start / batch_size + 1)): ${batch[*]}"
    # Keep nextest's fail-fast=false contract across batch boundaries.
    # Preserve the first error even when all later targets pass.
    # Nextest's terminal output can disappear in Nix logs. Consume one
    # fresh CI report per batch before the next invocation overwrites it.
    report="$target_dir/nextest/ci/junit.xml"
    rm -f -- "$report"
    cargo nextest run --profile ci --all-features "${batch[@]}" -E 'not test(serve_tests)' || {
      rc=$?
      if ((shard_status == 0)); then shard_status=$rc; fi
      echo "Shard $shard/$count failed ($rc): ${batch[*]}" >&2
    }
    if ! python3 -I - "$report" <<'PY'
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

report = Path(sys.argv[1])
if not report.is_file():
    sys.exit("No nextest batch report (check compilation and test discovery)")
root = ET.parse(report).getroot()
cases = root.findall(".//testcase")
if root.tag != "testsuites" or not cases or int(root.attrib["tests"]) != len(cases):
    sys.exit("Incomplete nextest batch report")
failed = 0
for case in cases:
    problem = case.find("failure")
    if problem is None:
        problem = case.find("error")
    if problem is None:
        continue
    failed += 1
    details = case.findtext("system-err") or problem.text or problem.get("message", "")
    print(f'Failed nextest case: {case.get("classname")} {case.get("name")}', file=sys.stderr)
    if details:
        print(details[-2048:], file=sys.stderr)
print(f"Nextest batch: {len(cases)} cases, {failed} failed")
if failed or int(root.attrib["failures"]) or int(root.attrib["errors"]):
    sys.exit(1)
PY
    then
      if ((shard_status == 0)); then shard_status=1; fi
    fi
    retired=0
    for arg in "${batch[@]}"; do
      # Cargo names each executable <target>-<16 hex digits>. The
      # nullglob setting above keeps absent files out of the loop.
      for binary in "$target_dir/debug/deps/${arg#--test=}"-????????????????; do
        if [[ -f $binary && -x $binary && ${binary##*-} =~ ^[0-9a-f]{16}$ ]]; then
          rm -- "$binary"
          retired=$((retired + 1))
        fi
      done
    done
    echo "Shard $shard/$count retired $retired test executables for ${#batch[@]} targets in $((SECONDS - batch_start))s"
  done
else
  cargo nextest run --all-features "${args[@]}" -E 'not test(serve_tests)'
fi

if [ "$shard" -eq 0 ]; then
  started=$SECONDS
  cargo nextest run --all-features --bins -E 'not test(serve_tests)'
  echo "Shard $shard/$count bins took $((SECONDS - started))s"
fi
if [ "$shard" -eq "$docs_shard" ]; then
  # nextest does not run doc tests (#6378).
  started=$SECONDS
  cargo test --all-features --doc
  echo "Shard $shard/$count docs took $((SECONDS - started))s"
fi
exit "$shard_status"
