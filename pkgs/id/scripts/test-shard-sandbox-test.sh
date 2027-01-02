#!/usr/bin/env bash
# Regression tests for test-shard-sandbox.sh argument and selection safety.
# Use a temporary fixture tree and stub cargo so the oracle is the logged
# invocation set: valid shards partition every target exactly once; invalid
# or empty shards never invoke cargo.
# Usage: test-shard-sandbox-test.sh
#   Accepts no positional arguments (operator-script argument contract,
#   #3352 / #10569): extra arguments are rejected before any fixture work.
set -euo pipefail

usage() {
  echo "Usage: test-shard-sandbox-test.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

script="$(cd "$(dirname "$0")" && pwd)/test-shard-sandbox.sh"
self="$(cd "$(dirname "$0")" && pwd)/test-shard-sandbox-test.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "test-shard-sandbox-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "${tmp}"' EXIT

mkdir -p "${tmp}/bin" "${tmp}/work/tests/nested"
cp "${script}" "${tmp}/work/test-shard-sandbox.sh"
for target in a b c d e f g h; do
  : >"${tmp}/work/tests/${target}.rs"
done
: >"${tmp}/work/tests/nested/main.rs"

cat >"${tmp}/bin/cargo" <<'EOF'
#!/bin/sh
printf 'cargo %s\n' "$*" >>"$CARGO_LOG"
EOF
chmod +x "${tmp}/bin/cargo"
export PATH="${tmp}/bin:${PATH}"
export CARGO_LOG="${tmp}/cargo.log"
cd "${tmp}/work"

# Non-batch tests use a minimal cargo stub that does not emit JUnit XML.
# The dedicated Nix batch fixture below re-exports NIX_BUILD_TOP explicitly.
unset NIX_BUILD_TOP CARGO_TARGET_DIR

fail() {
  echo "test-shard-sandbox-test.sh: FAIL: $1" >&2
  exit 1
}

check_shard() {
  local shard="$1" expected="$2" expected_calls="$3" cargo_calls
  : >"${CARGO_LOG}"
  bash ./test-shard-sandbox.sh "${shard}" 4 >"${tmp}/out" 2>"${tmp}/err" || {
    cat "${tmp}/err" >&2
    fail "valid shard ${shard}/4 exited non-zero"
  }
  grep -Fqx "${expected}" "${CARGO_LOG}" ||
    fail "shard ${shard}/4 did not make expected target invocation (log: $(cat "${CARGO_LOG}"))"
  cargo_calls="$(wc -l <"${CARGO_LOG}")"
  [[ ${cargo_calls} -eq ${expected_calls} ]] ||
    fail "shard ${shard}/4 made an unexpected number of cargo calls (log: $(cat "${CARGO_LOG}"))"
}

# Equal-size targets break ties by name and shard index. Shards 0 and
# 3 already carry one link unit each, for bins and docs respectively.
check_shard 0 'cargo nextest run --all-features --test=c --test=g -E not test(serve_tests)' 2
grep -Fqx 'cargo nextest run --all-features --bins -E not test(serve_tests)' "${CARGO_LOG}" ||
  fail 'shard 0 lost its --bins invocation'
check_shard 1 'cargo nextest run --all-features --test=a --test=d --test=h -E not test(serve_tests)' 1
check_shard 2 'cargo nextest run --all-features --test=b --test=e --test=nested -E not test(serve_tests)' 1
check_shard 3 'cargo nextest run --all-features --test=f -E not test(serve_tests)' 2
grep -Fqx 'cargo test --all-features --doc' "${CARGO_LOG}" ||
  fail 'last shard lost its --doc invocation'

# Oracle: the shard summary stays bounded as the selected test inventory
# grows. Printing every --test selector on one line creates a 100KB log line
# that makes GitHub Actions runner log processing stall before batch output.
mkdir -p "${tmp}/large-output/tests"
for i in {0000..5999}; do
  : >"${tmp}/large-output/tests/target_${i}_long_reproducible_test_selector_name.rs"
done
: >"${CARGO_LOG}"
(
  cd "${tmp}/large-output"
  bash "${script}" 0 4 >"${tmp}/large-output.out" 2>"${tmp}/large-output.err" || {
    cat "${tmp}/large-output.err" >&2
    fail 'large inventory shard plan failed'
  }
)
grep -Eq '^test-shard-sandbox 0/4 targets=[0-9]+ packages=[0-9]+$' "${tmp}/large-output.out" ||
  fail 'large inventory did not print a compact target-count summary'
max_line="$(awk 'length > max { max = length } END { print max + 0 }' "${tmp}/large-output.out")"
[[ ${max_line} -le 4096 ]] ||
  fail "large inventory emitted a ${max_line}-character log line"

# The former modulo assignment put both large targets on the same
# worker. The new plan must isolate them and preserve the whole set.
for name in a e; do
  head -c 262144 /dev/zero >"tests/$name.rs"
done
: >"$CARGO_LOG"
for shard in 0 1 2 3; do
  bash ./test-shard-sandbox.sh "$shard" 4 >"$tmp/out"
done
if grep -q -- '--test=a .*--test=e ' "$CARGO_LOG"; then fail 'heavy inputs co-located'; fi
printf '%s\n' a b c d e f g h nested >"$tmp/targets"
grep -oE -- '--test=[a-z]+' "$CARGO_LOG" | cut -d= -f2 | sort >"$tmp/picked"
diff -u "$tmp/targets" "$tmp/picked" || fail 'weighted partition dropped or repeated a target'
: >tests/a.rs
: >tests/e.rs

# A reservation on a tiny plan must not leave the last lane empty
# when it loses equal-cost ties to earlier lanes.
: >"$CARGO_LOG"
for shard in {0..6}; do
  bash ./test-shard-sandbox.sh "$shard" 7 >"$tmp/out" ||
    fail "small plan lost shard $shard"
done
grep -oE -- '--test=[a-z]+' "$CARGO_LOG" | cut -d= -f2 | sort >"$tmp/picked"
diff -u "$tmp/targets" "$tmp/picked" || fail 'small partition dropped or repeated a target'

# Measured work is in average selector units. With 300 unequal
# binaries and 302 units of extra work, each lane should cost 301.
# The bins lane takes the serial group first (7 + 260 + 34), while
# the docs lane takes the remaining links (35 + 266).
(
  # This recorder only checks assignment. The separate batch fixture
  # below provides the JUnit reports expected in a Nix build.
  unset NIX_BUILD_TOP
  mkdir -p "$tmp/timed/tests"
  cd "$tmp/timed"
  touch tests/loadgen_websocket.rs tests/case_{001..299}.rs
  # Uneven sizes must not let the serial lane absorb extra tiny links.
  for file in tests/case_{001..030}.rs; do
    head -c 65536 /dev/zero >"$file"
  done
  : >"$CARGO_LOG"
  for shard in 0 1; do
    bash "$script" "$shard" 2 >"$tmp/out"
    grep -oE -- '--test=[a-z_0-9]+' "$CARGO_LOG" | cut -d= -f2 >"$tmp/lane-$shard"
    : >"$CARGO_LOG"
  done
  grep -Fxq loadgen_websocket "$tmp/lane-0" || fail 'serial group assigned with docs'
  [[ $(wc -l <"$tmp/lane-0") == 34 && $(wc -l <"$tmp/lane-1") == 266 ]] ||
    fail 'serial group, bins or docs missing from cost model'
  printf '%s\n' case_{001..299} loadgen_websocket >"$tmp/timed-targets"
  sort "$tmp/lane-0" "$tmp/lane-1" >"$tmp/timed-picked"
  diff -u "$tmp/timed-targets" "$tmp/timed-picked" || fail 'timed partition lost or repeated a target'
)

# Decimal arguments with leading zeroes remain decimal, not Bash octal.
: >"${CARGO_LOG}"
bash ./test-shard-sandbox.sh 00 04 >"${tmp}/out" 2>"${tmp}/err" || {
  cat "${tmp}/err" >&2
  fail 'leading-zero decimal invocation failed'
}
grep -Fqx 'cargo nextest run --all-features --test=c --test=g -E not test(serve_tests)' "${CARGO_LOG}" ||
  fail 'leading-zero decimal invocation selected the wrong targets'
cargo_calls="$(wc -l <"${CARGO_LOG}")"
[[ ${cargo_calls} -eq 2 ]] ||
  fail 'leading-zero decimal invocation made an unexpected number of cargo calls'

# The largest signed Bash integer is valid as COUNT, including with leading
# zeroes; the next decimal value must be rejected rather than overflow.
: >"${CARGO_LOG}"
bash ./test-shard-sandbox.sh 0 0009223372036854775807 >"${tmp}/out" 2>"${tmp}/err" || {
  cat "${tmp}/err" >&2
  fail 'maximum signed integer count was rejected'
}
grep -Fqx 'cargo nextest run --all-features --test=a -E not test(serve_tests)' "${CARGO_LOG}" ||
  fail 'maximum signed integer count selected the wrong targets'
cargo_calls="$(wc -l <"${CARGO_LOG}")"
[[ ${cargo_calls} -eq 3 ]] ||
  fail 'maximum signed integer count made an unexpected number of cargo calls'

expect_invalid() {
  local expected="$1"
  shift
  : >"${CARGO_LOG}"
  if bash ./test-shard-sandbox.sh "$@" >"${tmp}/out" 2>"${tmp}/err"; then
    fail "invalid invocation unexpectedly succeeded: $*"
  fi
  [[ ! -s ${CARGO_LOG} ]] ||
    fail "invalid invocation reached cargo: $* (log: $(cat "${CARGO_LOG}"))"
  grep -Fq "${expected}" "${tmp}/err" || {
    cat "${tmp}/err" >&2
    fail "invalid invocation did not name ${expected}: $*"
  }
}

expect_invalid 'usage:'
expect_invalid 'usage:' 0 4 extra
expect_invalid 'SHARD' x 4
expect_invalid 'COUNT' 0 x
expect_invalid 'COUNT' 0 0
expect_invalid 'COUNT' 0 -1
expect_invalid 'SHARD' -1 4
expect_invalid 'SHARD' 4 4
expect_invalid 'SHARD' 5 4
expect_invalid 'SHARD must be less than COUNT' 9223372036854775807 9223372036854775807
expect_invalid 'SHARD exceeds the supported integer range' 0009223372036854775808 9223372036854775807
expect_invalid 'COUNT exceeds the supported integer range' 0 0009223372036854775808

# Own argument contract (#10569): this script takes no arguments either.
# A copy invoked with an extra argument must be rejected (exit 1, usage
# + unaccounted-argument on stderr) before any fixture work. TMPDIR is
# pointed at a fresh dir so a broken preflight would leave its mktemp
# tree behind as evidence.
mkdir -p "${tmp}/selfcheck-empty"
cp "$self" "${tmp}/selfcheck.sh"
rc=0
TMPDIR="${tmp}/selfcheck-empty" bash "${tmp}/selfcheck.sh" extra >"${tmp}/selfcheck.out" 2>"${tmp}/selfcheck.err" || rc=$?
[ "$rc" -eq 1 ] || fail "own extra argument exited $rc instead of 1"
grep -Fq 'Usage: test-shard-sandbox-test.sh' "${tmp}/selfcheck.err" ||
  fail 'own extra argument did not print usage'
grep -Fq 'unaccounted argument' "${tmp}/selfcheck.err" ||
  fail 'own extra argument did not report unaccounted argument'
if [ -n "$(ls -A "${tmp}/selfcheck-empty")" ]; then
  fail 'own extra argument did fixture work before rejection'
fi

# A valid range can still select no targets (for example a shard count
# larger than the target set); that must fail safely, never run unfiltered.
rm -rf tests
mkdir -p tests
: >tests/only.rs
: >"${CARGO_LOG}"
if bash ./test-shard-sandbox.sh 1 4 >"${tmp}/out" 2>"${tmp}/err"; then
  fail 'empty valid shard unexpectedly succeeded'
fi
[[ ! -s ${CARGO_LOG} ]] ||
  fail "empty valid shard reached cargo unfiltered: $(cat "${CARGO_LOG}")"
grep -Fq 'no test targets selected for shard 1/4' "${tmp}/err" || {
  cat "${tmp}/err" >&2
  fail 'empty valid shard did not explain the selection failure'
}

# An empty target set (no tests/*.rs at all, e.g. invoked from the
# wrong CWD) must also refuse before cargo: sorting an empty array
# through printf used to manufacture one empty-string target and
# invoke cargo with a bogus empty --test argument.
rm -rf tests
mkdir -p tests
: >"${CARGO_LOG}"
if bash ./test-shard-sandbox.sh 0 1 >"${tmp}/out" 2>"${tmp}/err"; then
  fail 'empty target set unexpectedly succeeded'
fi
[[ ! -s ${CARGO_LOG} ]] ||
  fail "empty target set reached cargo: $(cat "${CARGO_LOG}")"
grep -Fq 'no test targets found' "${tmp}/err" || {
  cat "${tmp}/err" >&2
  fail 'empty target set did not explain the failure'
}

# A dash-prefixed target file must reach cargo as a target name
# (--test=-dash), not be parsed as a flag (--test -dash).
: >tests/-dash.rs
: >"${CARGO_LOG}"
bash ./test-shard-sandbox.sh 0 1 >"${tmp}/out" 2>"${tmp}/err" || {
  cat "${tmp}/err" >&2
  fail 'dash-prefixed target invocation failed'
}
grep -Fqx 'cargo nextest run --all-features --test=-dash -E not test(serve_tests)' "${CARGO_LOG}" ||
  fail "dash-prefixed target not passed as --test=-dash (log: $(cat "${CARGO_LOG}"))"

# Boundary (#23834): duplicate target names (foo.rs + foo/main.rs)
# must refuse before cargo — dealing both breaks the partition.
: >tests/dup.rs
mkdir -p tests/dup
: >tests/dup/main.rs
expect_invalid 'duplicate test target: dup' 0 1
rm -rf tests/dup tests/dup.rs

# A newline in a target filename must refuse, not split into two
# forged targets through the newline-joined sort.
: >"$(printf 'tests/a\nb.rs')"
expect_invalid 'invalid test target name' 0 1
rm "$(printf 'tests/a\nb.rs')"

# A symlinked target entry imports a target from outside the tree;
# refuse it by name before cargo.
ln -s /dev/null tests/linked.rs
expect_invalid 'symlinked test target entry' 0 1
rm tests/linked.rs

# Empty mktemp output (#24253): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/bin/sh\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$self" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

# In a Nix build, more than one batch must keep the exact partition,
# clean only completed tests and retain failures across batches.
mkdir -p "$tmp/batches/tests" "$tmp/build"
for i in {00..32}; do
  : >"$tmp/batches/tests/case_$i.rs"
done
# The Nix sandbox patches checked-in scripts, but not this generated Bash stub.
printf '#!%s\n' "$BASH" >"$tmp/bin/cargo"
cat >>"$tmp/bin/cargo" <<'EOF'
set -euo pipefail
printf 'cargo %s\n' "$*" >>"$CARGO_LOG"
deps="$CARGO_TARGET_DIR/debug/deps"
mkdir -p "$deps"
if compgen -G "$deps/case_*-0123456789abcdef" >/dev/null; then
  echo "previous batch still on disk" >&2
  exit 80
fi
if [[ $* == *--test=case_16* ]]; then
  [[ -e $deps/case_00-0123456789abcdef.d && -x $deps/helper-0123456789abcdef ]] || exit 81
fi
if [[ $* == *--profile\ ci* ]]; then
  report="$CARGO_TARGET_DIR/nextest/ci/junit.xml"
  mkdir -p "${report%/*}"
  if [[ $* == *--test=case_16* ]]; then
    case ${FAIL_SECOND:-} in
      missing) exit 0 ;;
      incomplete)
        echo '<testsuites tests="1" failures="0" errors="0"/>' >"$report"
        exit 0
        ;;
      yes | masked)
        echo '<testsuites tests="1" failures="1" errors="0"><testsuite><testcase classname="id" name="planted"><failure>counterexample</failure></testcase></testsuite></testsuites>' >"$report"
        if [[ $FAIL_SECOND == yes ]]; then exit 82; fi
        exit 0
        ;;
    esac
  fi
  echo '<testsuites tests="1" failures="0" errors="0"><testsuite><testcase classname="id" name="passed"/></testsuite></testsuites>' >"$report"
fi
for arg in "$@"; do
  if [[ $arg == --test=* ]]; then
    name="$deps/${arg#--test=}-0123456789abcdef"
    touch "$name" "$name.d" "$deps/helper-0123456789abcdef"
    chmod +x "$name" "$deps/helper-0123456789abcdef"
  fi
done
EOF
(
  cd "$tmp/batches"
  export NIX_BUILD_TOP="$tmp/build"
  : >"$CARGO_LOG"
  bash "$script" 0 1 >"$tmp/out"
  {
    for first in 0 16 32; do
      printf 'cargo nextest run --profile ci --all-features'
      for ((i = first; i < first + 16 && i < 33; i++)); do
        printf ' --test=case_%02d' "$i"
      done
      printf ' -E not test(serve_tests)\n'
    done
    echo 'cargo nextest run --all-features --bins -E not test(serve_tests)'
    echo 'cargo test --all-features --doc'
  } >"$tmp/expected"
  diff -u "$tmp/expected" "$CARGO_LOG" || fail 'batch partition or filters changed'
  : >"$CARGO_LOG"
  rc=0
  FAIL_SECOND=yes bash "$script" 0 1 >"$tmp/out" 2>"$tmp/err" || rc=$?
  [[ $rc -eq 82 ]] || fail 'failed batch status lost'
  grep -Fq 'Failed nextest case: id planted' "$tmp/err" || fail 'lost failing test name'
  grep -Fq 'counterexample' "$tmp/err" || fail 'lost failure details'
  diff -u "$tmp/expected" "$CARGO_LOG" || fail 'failed batch suppressed later tests'
  for fault in missing incomplete masked; do
    : >"$CARGO_LOG"
    if FAIL_SECOND="$fault" bash "$script" 0 1 >"$tmp/out" 2>"$tmp/err"; then
      fail "accepted $fault nextest report"
    fi
    diff -u "$tmp/expected" "$CARGO_LOG" || fail "$fault report suppressed later tests"
  done
)

# Oracle: each eligible Cargo integration name occurs once, including a
# shared root/member name. Non-default and independently run targets stay out.
(
  mkdir -p "$tmp/members"/{tests,crates/id-core/tests}
  cd "$tmp/members"
  touch Cargo.toml tests/shared.rs crates/id-core/tests/{shared,member_only}.rs
  cat >justfile <<'EOF'
test-crate-integration:
    cargo nextest run --all-features -p id-core --test probe_petname_load
EOF
  printf '#!%s\n' "$BASH" >"$tmp/bin/cargo"
  cat >>"$tmp/bin/cargo" <<'EOF'
if [[ $1 == metadata ]]; then
  cat <<JSON
{
  "workspace_default_members":["root","core","pg","intake"],
  "packages":[
    {"id":"root","name":"id","manifest_path":"$PWD/Cargo.toml","targets":[
      {"kind":["test"],"test":true,"name":"shared"}]},
    {"id":"core","name":"id-core","manifest_path":"$PWD/crates/id-core/Cargo.toml","targets":[
      {"kind":["test"],"test":true,"name":"shared","src_path":"$PWD/crates/id-core/tests/shared.rs"},
      {"kind":["test"],"test":true,"name":"${MEMBER_NAME:-member_only}","src_path":"$PWD/crates/id-core/tests/member_only.rs"},
      {"kind":["test"],"test":true,"name":"probe_petname_load"},
      {"kind":["lib"],"test":true,"name":"id_core"}]},
    {"id":"pg","name":"id-pg"},
    {"id":"intake","name":"id-import-local"},
    {"id":"other","name":"id-native-shell"}
  ]
}
JSON
  exit 0
fi
printf 'cargo %s\n' "$*" >>"$CARGO_LOG"
EOF
  : >"$CARGO_LOG"
  for shard in 0 1; do
    bash "$script" "$shard" 2 >"$tmp/out"
    if [[ $shard == 0 ]] && grep -q -- '--doc' "$CARGO_LOG"; then
      fail 'member tests omitted when choosing the docs lane'
    fi
  done
  [[ $(grep -c -- '--doc' "$CARGO_LOG") == 1 ]] || fail 'member plan lost docs'
  grep -oE -- '--test=[a-z_]+' "$CARGO_LOG" | sort >"$tmp/member-plan"
  printf '%s\n' --test=member_only --test=shared >"$tmp/member-expected"
  diff -u "$tmp/member-expected" "$tmp/member-plan" || fail 'workspace test target lost or repeated'
  [[ $(grep -c -- '--package=id --package=id-core --test=' "$CARGO_LOG") == 2 ]] ||
    fail 'wrong package set for member tests'
  : >"$CARGO_LOG"
  if MEMBER_NAME='bad:target' bash "$script" 0 1 >"$tmp/out" 2>"$tmp/err"; then
    fail 'unsafe member name accepted'
  fi
  [[ ! -s $CARGO_LOG ]] || fail 'unsafe member metadata reached the test runner'
  cat >justfile <<'EOF'
test-crate-integration:
    cargo nextest run --all-features -p id-core --test missing_alias
EOF
  if bash "$script" 0 1 >"$tmp/out" 2>"$tmp/err"; then
    fail 'missing dedicated target accepted'
  fi
  [[ ! -s $CARGO_LOG ]] || fail 'unknown dedicated test reached the runner'
)

echo 'test-shard-sandbox tests passed'
