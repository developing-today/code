#!/usr/bin/env bash
# Run one COUNT-th slice of the integration tests (sandbox-safe: excludes
# serve_tests requiring network). Usage: test-shard-sandbox.sh SHARD COUNT
#
# Use Cargo metadata for eligible default-member integration tests. The
# root and member target names are partitioned together. Shared names
# run once across all selected packages.
# Assign heavier targets first, charging for both source size and the
# fixed cost of linking each executable, plus measured serial work.
# All workers compute the same plan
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

# Use the source as a stable estimate, not a claim about elapsed seconds.
# We log timings below for comparing future runs. Bound the heap by actual
# target count even when COUNT is the largest supported signed integer.
assigned="$(
  python3 -I - "$shard" "$count" "${targets[@]}" <<'PY'
import heapq
import json
import re
import shlex
import subprocess
import sys
from pathlib import Path

shard, count = map(int, sys.argv[1:3])
names = sys.argv[3:]
unit = 16 * 1024


def root_weight(name):
    path = Path("tests") / (name + ".rs")
    if not path.is_file():
        path = Path("tests") / name / "main.rs"
    return unit + path.stat().st_size


weights = {name: root_weight(name) for name in names}
if Path("Cargo.toml").is_file():
    # --test=name selects all matching targets in the chosen packages.
    # Keep shared names together and charge the linker cost for every owner.
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--no-deps", "--locked", "--offline", "--format-version=1",
    ]))
    default = set(data["workspace_default_members"])
    packages = []
    root_seen = set()
    root = Path.cwd().resolve()
    # Read the actual dedicated recipe, so adding a target there cannot
    # silently run it a second time here. Reject unrecognized selections.
    match = re.search(r"^test-crate-integration:\n[ \t]+(.+)$", Path("justfile").read_text(), re.M)
    if not match:
        raise ValueError("missing test-crate-integration recipe")
    command = shlex.split(match[1])
    if command[:4] != ["cargo", "nextest", "run", "--all-features"]:
        raise ValueError("unexpected integration test command")
    dedicated_packages, dedicated_targets = set(), set()
    flags = command[4:]
    if len(flags) % 2:
        raise ValueError("unpaired integration selector")
    for flag, value in zip(flags[::2], flags[1::2]):
        if flag == "-p":
            dedicated_packages.add(value)
        elif flag == "--test":
            dedicated_targets.add(value)
        else:
            raise ValueError(f"unexpected integration selector: {flag}")
    if not dedicated_packages or not dedicated_targets:
        raise ValueError("empty dedicated integration selection")
    assigned_elsewhere = set()
    member_targets = 0
    for pkg in data["packages"]:
        if pkg["id"] not in default:
            continue
        default.remove(pkg["id"])
        crate = pkg["name"]
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", crate):
            raise ValueError(f"invalid package name: {crate!r}")
        # Dedicated --tests runs in postgrest-contract and native-formats.
        if crate in ("id-pg", "id-import-local"):
            continue
        packages.append(crate)
        directory = Path(pkg["manifest_path"]).resolve().parent
        for target in pkg["targets"]:
            if target["kind"] != ["test"] or not target["test"]:
                continue
            name = target["name"]
            if not re.fullmatch(r"[a-zA-Z0-9_-]+", name):
                raise ValueError(f"invalid member target: {name!r}")
            if directory == root:
                root_seen.add(name)
                continue
            if crate in dedicated_packages and name in dedicated_targets:
                assigned_elsewhere.add(name)
                continue
            path = Path(target["src_path"])
            if not path.is_file() or path.is_symlink() or not path.resolve().is_relative_to(directory):
                raise ValueError(f"invalid member test path: {path}")
            weights[name] = weights.get(name, 0) + unit + path.stat().st_size
            member_targets += 1
    if default or root_seen != set(names) or not member_targets:
        raise ValueError(f"incomplete test inventory: {default}, {root_seen ^ set(names)}")
    if assigned_elsewhere != dedicated_targets or not dedicated_packages.issubset(packages):
        raise ValueError("dedicated integration selectors missing from workspace metadata")
    if assigned_elsewhere.intersection(weights):
        raise ValueError("dedicated crate integration target overlaps a shard")
    print(f"Workspace plan: {len(names)} root + {member_targets} member targets "
          f"across {len(weights)} names", file=sys.stderr)
    for crate in sorted(packages):
        print(f"package:{crate}")

# Select docs from the complete inventory. When COUNT exceeds even
# the member-inclusive total, keep both auxiliary steps on lane zero.
docs = count - 1 if count <= len(weights) else 0
print(f"docs:{docs}")
lanes = min(count, len(weights))
# Expanded run 53114180740: a typical 16-target batch took 15-18 s.
# First balance fixed work in units of one linked selector per second.
# Assign one slot per lane before accounting for the remaining links.
fixed = [0] * lanes
if len(weights) >= 2 * count:
    # Runs 53090070858 and 53114180740: bins 7 s, docs 34-35 s.
    spare = len(weights) // count - 1
    fixed[0] += min(7, spare)
    fixed[docs] += min(35, spare)
serial = "loadgen_websocket"
if serial in names:
    # Fleet 53118706711 measured 259.59 s in just the nine slowest cases.
    # This nextest group is intentionally single-threaded.
    serial_lane = min(range(lanes), key=fixed.__getitem__)
    fixed[serial_lane] += 260
remaining = [1] * lanes
queue = [(cost + 1, n) for n, cost in enumerate(fixed)]
heapq.heapify(queue)
for _ in range(len(weights) - lanes):
    used, owner = heapq.heappop(queue)
    remaining[owner] += 1
    heapq.heappush(queue, (used + 1, owner))

# Source size breaks ties within these quotas. Charging serial seconds
# as source bytes alone lets the busy lane catch up on tiny inputs.
selected = []
typical = sum(weights.values()) // len(weights)
load = [cost * typical for cost in fixed]
if serial in names:
    remaining[serial_lane] -= 1
    load[serial_lane] += weights.pop(serial)
    if shard == serial_lane:
        selected.append(serial)
queue = [(cost, n) for n, cost in enumerate(load) if remaining[n]]
heapq.heapify(queue)
for cost, name in sorted((-w, name) for name, w in weights.items()):
    used, owner = heapq.heappop(queue)
    remaining[owner] -= 1
    if remaining[owner]:
        heapq.heappush(queue, (used - cost, owner))
    if owner == shard:
        selected.append(name)
for name in sorted(selected):
    print(name)
PY
)"
args=()
packages=()
while IFS= read -r target; do
  # --test=<name> preserves dash-prefixed targets as names.
  if [[ $target == package:* ]]; then
    packages+=("--package=${target#package:}")
  elif [[ $target == docs:* ]]; then
    docs_shard="${target#docs:}"
  elif [[ -n $target ]]; then
    args+=("--test=$target")
  fi
done <<<"$assigned"

if ((${#args[@]} == 0)); then
  printf '%s: no test targets selected for shard %s/%s\n' \
    "$(basename "$0")" "${shard}" "${count}" >&2
  exit 1
fi

# The full shard's selector dump exceeded 100KB and stalled GitHub Actions
# runner log processing before any batch markers were visible. Keep this
# summary bounded so the per-batch lines below remain observable.
printf 'test-shard-sandbox %s/%s targets=%d packages=%d\n' \
  "$shard" "$count" "${#args[@]}" "${#packages[@]}"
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
    cargo nextest run --profile ci --all-features "${packages[@]}" "${batch[@]}" -E 'not test(serve_tests)' || {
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
  cargo nextest run --all-features "${packages[@]}" "${args[@]}" -E 'not test(serve_tests)'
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
