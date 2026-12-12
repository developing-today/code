#!/usr/bin/env bash
# id-bench-compare.test.sh — tests for id-bench-compare.sh (#1619).
#
# Covers the three defects fixed for #1619 and the three malformed-line
# shapes fixed for #6876 (non-numeric median, missing median, duplicate
# bench lines) — unit-mismatched rows and
# zero-baseline rows are reported as incomparable (no percent, no
# verdict), and a non-numeric BENCH_REGRESSION_THRESHOLD_PCT is a
# config error (non-zero exit) — plus the unchanged behaviour:
# same-unit comparisons, not-run / no-baseline rows, and the
# missing-files exit-0 path.
#
# Runs anywhere bash+awk exist:
#   .github/scripts/id-bench-compare.test.sh
set -u

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
compare="$script_dir/id-bench-compare.sh"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

failures=0

pass() { echo "ok - $1"; }
fail() {
  echo "FAIL - $1" >&2
  failures=$((failures + 1))
}

assert_contains() { # <desc> <haystack> <needle>
  case "$2" in
  *"$3"*) pass "$1" ;;
  *) fail "$1 (missing: $3)" ;;
  esac
}

assert_not_contains() { # <desc> <haystack> <needle>
  case "$2" in
  *"$3"*) fail "$1 (unexpected: $3)" ;;
  *) pass "$1" ;;
  esac
}

assert_exit() { # <desc> <expected> <actual>
  if [ "$2" -eq "$3" ]; then pass "$1"; else fail "$1 (exit $3, want $2)"; fi
}

# --- unit mismatch: no percent, no verdict, both units shown --------
printf 'bench alpha unit=us_per_event median=100.000 min=99.000 reps=5\n' >"$tmp/base-unit.txt"
printf 'bench alpha unit=ms_per_event median=0.200 min=0.190 reps=5\n' >"$tmp/cur-unit.txt"
out="$("$compare" "$tmp/cur-unit.txt" "$tmp/base-unit.txt")"
code=$?
assert_exit "unit mismatch exits 0" 0 "$code"
assert_contains "unit mismatch is incomparable" "$out" "incomparable (unit changed)"
assert_contains "unit mismatch shows baseline unit" "$out" "us_per_event"
assert_contains "unit mismatch shows current unit" "$out" "ms_per_event"
assert_not_contains "unit mismatch prints no percent" "$out" "-99.8%"
assert_contains "summary calls out incomparable rows" "$out" "could not be compared"
assert_contains "summary names the unit change" "$out" "unit changed: us_per_event"

# --- zero baseline: incomparable, never inf/nan ----------------------
printf 'bench beta unit=us_per_event median=0.000 min=0.000 reps=5\n' >"$tmp/base-zero.txt"
printf 'bench beta unit=us_per_event median=50.000 min=49.000 reps=5\n' >"$tmp/cur-zero.txt"
out="$("$compare" "$tmp/cur-zero.txt" "$tmp/base-zero.txt")"
code=$?
assert_exit "zero baseline exits 0" 0 "$code"
assert_contains "zero baseline is incomparable" "$out" "incomparable (zero baseline)"
assert_not_contains "zero baseline prints no inf" "$out" "inf"
assert_not_contains "zero baseline prints no nan" "$out" "nan"

# --- bad threshold: config error, non-zero exit, clear message -------
BENCH_REGRESSION_THRESHOLD_PCT=abc "$compare" "$tmp/cur-zero.txt" "$tmp/base-zero.txt" \
  >"$tmp/bad-out.txt" 2>"$tmp/bad-err.txt"
code=$?
if [ "$code" -ne 0 ]; then pass "bad threshold exits non-zero"; else fail "bad threshold exits non-zero (exit 0)"; fi
err="$(cat "$tmp/bad-err.txt")"
assert_contains "bad threshold names the variable" "$err" "BENCH_REGRESSION_THRESHOLD_PCT"

# a decimal threshold is valid and still flags regressions
printf 'bench gamma unit=us_per_event median=100.000 min=99.000 reps=5\n' >"$tmp/base-ok.txt"
printf 'bench gamma unit=us_per_event median=106.000 min=105.000 reps=5\n' >"$tmp/cur-ok.txt"
out="$(BENCH_REGRESSION_THRESHOLD_PCT=5.5 "$compare" "$tmp/cur-ok.txt" "$tmp/base-ok.txt")"
code=$?
assert_exit "decimal threshold exits 0" 0 "$code"
assert_contains "decimal threshold flags regression" "$out" "⚠️ regression"

# --- same-unit behaviour unchanged ------------------------------------
out="$("$compare" "$tmp/cur-ok.txt" "$tmp/base-ok.txt")"
assert_contains "same-unit prints percent" "$out" "+6.0%"
assert_contains "same-unit under default threshold is ok" "$out" "| ok |"

printf 'bench gamma unit=us_per_event median=130.000 min=129.000 reps=5\n' >"$tmp/cur-reg.txt"
out="$("$compare" "$tmp/cur-reg.txt" "$tmp/base-ok.txt")"
assert_contains "same-unit regression percent" "$out" "+30.0%"
assert_contains "same-unit regression flagged" "$out" "⚠️ regression"

# --- not-run / no-baseline rows unchanged ------------------------------
printf 'bench delta unit=us_per_event median=10.000 min=9.000 reps=5\n' >>"$tmp/base-ok.txt"
printf 'bench epsilon unit=us_per_event median=5.000 min=4.000 reps=5\n' >>"$tmp/cur-ok.txt"
out="$("$compare" "$tmp/cur-ok.txt" "$tmp/base-ok.txt")"
assert_contains "missing current row is not run" "$out" "not run"
assert_contains "missing baseline row is no baseline" "$out" "no baseline"

# --- malformed current lines are loud, never results (#6876) -----------
printf 'bench alpha unit=ns median=100\nbench beta unit=ns median=200\nbench gamma unit=ns median=50\n' >"$tmp/base-mal.txt"
printf 'bench alpha unit=ns median=abc\nbench beta unit=ns median=260\nbench gamma unit=ns\n' >"$tmp/cur-mal.txt"
out="$("$compare" "$tmp/cur-mal.txt" "$tmp/base-mal.txt")"
code=$?
assert_exit "malformed lines exit 0" 0 "$code"
assert_contains "non-numeric median is malformed" "$out" "alpha"
assert_contains "non-numeric median named in summary" "$out" "non-numeric median"
assert_contains "missing median is malformed" "$out" "missing median field"
assert_contains "malformed rows are incomparable" "$out" "incomparable (malformed bench line)"
assert_not_contains "non-numeric median never coerces to -100%" "$out" "-100.0%"
assert_not_contains "missing median never reads as not run" "$out" "not run"
assert_contains "well-formed row in same run still flags" "$out" "+30.0%"

# --- malformed baseline line: incomparable, not a number ---------------
printf 'bench delta unit=ns median=xyz\n' >"$tmp/base-bad.txt"
printf 'bench delta unit=ns median=60\n' >"$tmp/cur-bad.txt"
out="$("$compare" "$tmp/cur-bad.txt" "$tmp/base-bad.txt")"
assert_contains "baseline malformed is incomparable" "$out" "incomparable (malformed bench line)"
assert_contains "baseline malformed names the side" "$out" "baseline: non-numeric median"

# --- duplicate bench lines are surfaced, never a silent overwrite -------
printf 'bench alpha unit=ns median=100\n' >"$tmp/base-dup.txt"
printf 'bench alpha unit=ns median=200\nbench alpha unit=ns median=100\n' >"$tmp/cur-dup.txt"
out="$("$compare" "$tmp/cur-dup.txt" "$tmp/base-dup.txt")"
assert_contains "duplicate is malformed" "$out" "duplicate bench line"
assert_contains "duplicate row is incomparable" "$out" "incomparable (malformed bench line)"
assert_not_contains "duplicate never reports the overwritten +0.0% ok" "$out" "+0.0%"

# --- matrix mode (#5896): identity is the full tuple, never the name --
man_fleet='{"type":"manifest","schema_version":1,"run_id":"1-1","git_sha":"abc","started_at_utc":"2026-11-15T00:00:00Z","machine_class":"fleet-laptop","os":"linux","arch":"x86_64","cpu_threads":16,"toolchain":"unknown","build_profile":"release","generator_version":1,"seed":22897}'
cell() { # <workload> <interface> <value>
  printf '{"type":"cell","run_id":"1-1","workload_id":"%s","interface_id":"%s","configuration_id":"standard-default","scale":"S1","status":"measured","metrics":[{"metric":"latency","statistic":"median","unit":"us_per_append","value":%s,"sample_count":5,"samples":[%s]}]}\n' "$1" "$2" "$3" "$3"
}
{
  echo "$man_fleet"
  cell alpha in_process 100.000
  cell alpha iroh 100.000
} >"$tmp/base-matrix.jsonl"
{
  echo "$man_fleet"
  cell alpha in_process 130.000
  cell alpha iroh 100.000
} >"$tmp/cur-matrix.jsonl"
out="$("$compare" "$tmp/cur-matrix.jsonl" "$tmp/base-matrix.jsonl")"
code=$?
assert_exit "matrix mode exits 0" 0 "$code"
assert_contains "matrix regression keys on interface identity" "$out" "alpha/in_process/standard-default latency/median"
assert_contains "matrix regression percent" "$out" "+30.0%"
assert_contains "same-name different-interface cell stays ok" "$out" "alpha/iroh/standard-default latency/median | us_per_append | 100.000 | 100.000 | +0.0% | ok"
assert_contains "matrix summary counts one regression" "$out" "1 cell(s) regressed"

# machine-class mismatch: incomparable, never compared across classes
man_ci='{"type":"manifest","schema_version":1,"run_id":"2-2","git_sha":"def","started_at_utc":"2026-11-15T00:00:00Z","machine_class":"ci-runner","os":"linux","arch":"x86_64","cpu_threads":4,"toolchain":"unknown","build_profile":"release","generator_version":1,"seed":22897}'
{
  echo "$man_ci"
  cell alpha in_process 50.000
  cell alpha iroh 50.000
} >"$tmp/cur-ci.jsonl"
out="$("$compare" "$tmp/cur-ci.jsonl" "$tmp/base-matrix.jsonl")"
assert_contains "machine-class mismatch is incomparable" "$out" "incomparable (machine class differs)"
assert_not_contains "machine-class mismatch prints no percent" "$out" "-50.0%"

# explicit non-measured status in current is reported, not "not run"
{
  echo "$man_fleet"
  cell alpha in_process 100.000
  printf '%s\n' '{"type":"cell","run_id":"1-1","workload_id":"alpha","interface_id":"iroh","configuration_id":"standard-default","scale":"S1","status":"unsupported","reason":"no adapter","metrics":[]}'
} >"$tmp/cur-unsup.jsonl"
out="$("$compare" "$tmp/cur-unsup.jsonl" "$tmp/base-matrix.jsonl")"
assert_contains "unsupported cell reported with its status" "$out" "| unsupported |"
assert_not_contains "unsupported cell never reads as not run" "$out" "not run"

# --- missing files still exit 0 ----------------------------------------
out="$("$compare" "$tmp/does-not-exist.txt" "$tmp/base-ok.txt")"
code=$?
assert_exit "missing current file exits 0" 0 "$code"
assert_contains "missing current file is reported" "$out" "not found"

# --- boundary (#23749): zero compared rows is no verdict, empty/
# option args and empty/unbounded threshold are usage errors --------
: >"$tmp/empty-cur.txt"; : >"$tmp/empty-base.txt"
out="$("$compare" "$tmp/empty-cur.txt" "$tmp/empty-base.txt")"; code=$?
assert_exit "zero rows exits 0 (non-blocking)" 0 "$code"
assert_contains "zero rows named" "$out" "No benchmarks were compared"
assert_not_contains "zero rows prints no checkmark verdict" "$out" "No benchmark regressed"
"$compare" "" "" >/dev/null 2>&1; assert_exit "empty args exit 2" 2 "$?"
"$compare" --help >/dev/null 2>&1; assert_exit "option arg exits 2" 2 "$?"
BENCH_REGRESSION_THRESHOLD_PCT=999999999 "$compare" "$tmp/cur-ok.txt" "$tmp/base-ok.txt" >/dev/null 2>&1
assert_exit "unbounded threshold exits 2" 2 "$?"
BENCH_REGRESSION_THRESHOLD_PCT= "$compare" "$tmp/cur-ok.txt" "$tmp/base-ok.txt" >/dev/null 2>&1
assert_exit "empty threshold exits 2" 2 "$?"

# --- boundary (#23827): JSONL exponent values parse whole, never
# truncated at the e (1.5e3 against a 1000 baseline is +50%, not -99.9%)
{
  echo "$man_fleet"
  cell alpha in_process 1000
} >"$tmp/base-exp.jsonl"
{
  echo "$man_fleet"
  cell alpha in_process 1.5e3
} >"$tmp/cur-exp.jsonl"
out="$("$compare" "$tmp/cur-exp.jsonl" "$tmp/base-exp.jsonl")"
assert_contains "exponent value compares whole" "$out" "+50.0%"
assert_not_contains "exponent value never truncates to 1.5" "$out" "-99.9%"

if [ "$failures" -gt 0 ]; then
  echo "$failures test(s) failed" >&2
  exit 1
fi
echo "all id-bench-compare tests passed"
