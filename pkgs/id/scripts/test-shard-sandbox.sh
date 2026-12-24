#!/usr/bin/env bash
# Run one COUNT-th slice of the integration tests (sandbox-safe: excludes
# serve_tests requiring network). Usage: test-shard-sandbox.sh SHARD COUNT
#
# Test targets are globbed from tests/ at run time and dealt round-robin
# across shards, so a new test target joins exactly one shard
# automatically. The shards together cover every target test-sandbox
# covers; shard 0 also runs the bin unit tests and the doc tests, which
# the per-target shards skip. Lib unit tests stay in test-unit. The PR
# gate runs 4 shards in parallel instead of the single serial
# test/test-web pair (#869).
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

args=()
for i in "${!targets[@]}"; do
  if [ $((i % count)) -eq "$shard" ]; then
    # --test=<name> form: a dash-prefixed target file (tests/-foo.rs)
    # must reach cargo as a target name, not be parsed as a flag.
    args+=("--test=${targets[$i]}")
  fi
done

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
  target_dir="$(mktemp -d "$NIX_BUILD_TOP/id-shard.XXXXXXXX")"
  [[ -n $target_dir && -d $target_dir ]] || exit 1
  export CARGO_TARGET_DIR="$target_dir"
  for ((start = 0; start < ${#args[@]}; start += batch_size)); do
    batch=("${args[@]:start:batch_size}")
    echo "Running shard $shard/$count batch $((start / batch_size + 1)): ${batch[*]}"
    # Keep nextest's fail-fast=false contract across batch boundaries.
    # Preserve the first error even when all later targets pass.
    NEXTEST_PROFILE=ci NEXTEST_FAILURE_OUTPUT=immediate-final \
      cargo nextest run --all-features "${batch[@]}" -E 'not test(serve_tests)' || {
      rc=$?
      if ((shard_status == 0)); then shard_status=$rc; fi
      echo "Shard $shard/$count failed ($rc): ${batch[*]}" >&2
      # The Nix build log may show only nextest's exit status. Report
      # failures before the next batch replaces the CI profile's XML.
      report="$target_dir/nextest/ci/junit.xml"
      if [[ -s $report ]]; then
        grep -B 2 -A 12 -E '<(failure|error)( |>)' "$report" >&2 || :
      fi
    }
    for arg in "${batch[@]}"; do
      # Cargo names each executable <target>-<16 hex digits>. The
      # nullglob setting above keeps absent files out of the loop.
      for binary in "$target_dir/debug/deps/${arg#--test=}"-????????????????; do
        if [[ -f $binary && -x $binary && ${binary##*-} =~ ^[0-9a-f]{16}$ ]]; then
          rm -- "$binary"
        fi
      done
    done
  done
else
  cargo nextest run --all-features "${args[@]}" -E 'not test(serve_tests)'
fi

if [ "$shard" -eq 0 ]; then
  cargo nextest run --all-features --bins -E 'not test(serve_tests)'
  # nextest does not run doc tests; keep them on cargo test so shard 0
  # still covers exactly what it covered before (#6378).
  cargo test --all-features --doc
fi
exit "$shard_status"
