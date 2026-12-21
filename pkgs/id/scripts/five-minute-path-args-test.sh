#!/usr/bin/env bash
# Regression test for five-minute-path.sh argument contract (#12595, #3352).
# Unaccounted arguments, missing values, and invalid values must be
# rejected with exit 2 before any tool runs; --help and --dry-run must
# exit 0 without running any tool.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/five-minute-path.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "five-minute-path-args-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "five-minute-path-args-test: FAIL: $1" >&2
  exit 1
}

# Stub git/cargo to prove no clone/build work happens when arg
# rejection is broken (rejection must occur before tool checks).
mkdir -p "$tmp/bin"
for tool in git cargo; do
  cat >"$tmp/bin/$tool" <<'SH'
#!/usr/bin/env bash
echo "$0-ran" >>"$TRACE"
exit 0
SH
  chmod +x "$tmp/bin/$tool"
done

export TRACE="$tmp/trace"
PATH="$tmp/bin:$PATH"

# Every case below must exit 2, name the offending argument, and run
# no tool.
run_reject() {
  local desc="$1"
  shift
  if (cd "$tmp" && bash "$script" "$@" >out 2>err); then
    fail "$desc was accepted"
  fi
  [ ! -f "$TRACE" ] || fail "$desc ran a tool despite rejection"
  grep -q 'usage error' "$tmp/err" || fail "$desc printed no usage error"
  grep -q 'usage: five-minute-path.sh' "$tmp/err" || fail "$desc printed no usage line"
}

run_reject "unexpected positional" unexpected
run_reject "unknown flag" --bogus
run_reject "unknown flag with value" --bogus=1
run_reject "missing --dir value" --dir
run_reject "empty --dir=value" --dir=
run_reject "missing --budget value" --budget
run_reject "non-numeric --budget" --budget soon
run_reject "zero --budget" --budget 0
run_reject "out-of-range --iroh-port" --iroh-port 70000
run_reject "bad --world name" --world 'UPPER SPACE'
run_reject "missing --id-bin file" --id-bin "$tmp/no-such-id"
run_reject "non-empty --dir" --dir "$tmp/bin"
run_reject "dash-prefixed --repo" --repo=--upload-pack=evil
run_reject "dash-prefixed --repo value" --repo --upload-pack=evil

# --help exits 0 and prints the contract.
bash "$script" --help >"$tmp/help" 2>"$tmp/help.err" || fail "--help failed"
grep -q 'Usage: five-minute-path.sh' "$tmp/help" || fail "--help printed no usage"
grep -q 'Argument contract (#3352)' "$tmp/help" || fail "--help printed no contract note"
[ ! -f "$TRACE" ] || fail "--help ran a tool"

# --dry-run exits 0, prints the steps, and runs no tool.
bash "$script" --dry-run --dir "$tmp/run" >"$tmp/dry" 2>"$tmp/dry.err" || fail "--dry-run failed"
grep -q 'git clone' "$tmp/dry" || fail "--dry-run printed no clone step"
grep -q 'cargo build' "$tmp/dry" || fail "--dry-run printed no build step"
grep -q -- '--profile bootstrap' "$tmp/dry" || fail "--dry-run does not use the fast bootstrap build profile"
grep -q 'target/bootstrap/id' "$tmp/dry" || fail "--dry-run does not point to the bootstrap binary"
# The build step must keep the default features (the lib variant):
# --no-default-features strips the `world` feature the serve step
# needs, and serve exits at startup (#12231 timed run 46318435588).
grep -q -- '--no-default-features' "$tmp/dry" && fail "--dry-run build step strips default features (serve would have no world support)"
grep -q 'world join' "$tmp/dry" || fail "--dry-run printed no join step"
[ ! -f "$TRACE" ] || fail "--dry-run ran a tool"
[ ! -e "$tmp/run" ] || fail "--dry-run created the run directory"

# Leading-zero numeric options are decimal, not octal: validation
# accepts them, so they must be normalized before bash arithmetic
# sees them in the deadline computation (#23653).
bash "$script" --dry-run --budget=08 --step-timeout=09 --join-timeout=010 --iroh-port=017001 >"$tmp/dry-zeros" 2>&1 || fail "--dry-run with leading-zero options failed"
grep -q 'budget: 8s' "$tmp/dry-zeros" || fail "leading-zero --budget was not normalized to decimal"
grep -q 'iroh port: 17001' "$tmp/dry-zeros" || fail "leading-zero --iroh-port was not normalized to decimal"
[ ! -f "$TRACE" ] || fail "leading-zero --dry-run ran a tool"

# --dry-run with --id-bin skips the clone/build steps.
bash "$script" --dry-run --id-bin "$tmp/bin/git" >"$tmp/dry-bin" 2>&1 || fail "--dry-run --id-bin failed"
grep -q 'clone: skipped' "$tmp/dry-bin" || fail "--dry-run --id-bin printed no clone skip"
grep -q 'build: skipped' "$tmp/dry-bin" || fail "--dry-run --id-bin printed no build skip"

# A serve that dies at startup must surface its own output in the
# script's output (#12231): callers that keep only the script's
# output (CI / fleet-command run records) otherwise lose the one
# artifact that explains the failure — the run directory, serve log
# included, stays behind on the runner.
cat >"$tmp/bin/id-stub" <<'SH'
#!/usr/bin/env bash
for arg in "$@"; do
  if [ "$arg" = "serve" ]; then
    echo "STUB-SERVE-FATAL-MARKER" >&2
    exit 3
  fi
done
exit 0
SH
chmod +x "$tmp/bin/id-stub"
if (cd "$tmp" && bash "$script" --id-bin "$tmp/bin/id-stub" --dir "$tmp/run-fail" >serve-out 2>serve-err); then
  fail "dying serve was accepted"
fi
grep -q 'serve exited' "$tmp/serve-err" || fail "dying serve printed no serve failure"
grep -q 'STUB-SERVE-FATAL-MARKER' "$tmp/serve-err" || fail "serve log was not echoed into the script output"

# Empty mktemp output (#24252): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$script")/five-minute-path-args-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "five-minute-path-args tests passed"
