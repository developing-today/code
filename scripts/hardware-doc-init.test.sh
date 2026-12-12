#!/usr/bin/env bash
# Contract tests for hardware-doc-init.sh (#24014): an ensure_link
# failure (e.g. doc/hardware present as a regular file, refused) must
# make the script exit nonzero instead of reporting success; the
# happy-path link exits 0 and is re-runnable. Hermetic fixtures.
set -u
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
script="$here/hardware-doc-init.sh"
tmp="$(mktemp -d)" || { echo "FAIL: mktemp -d failed" >&2; exit 1; }
[[ -n $tmp && -d $tmp ]] || { echo "FAIL: mktemp -d returned no directory" >&2; exit 1; }
trap 'rm -rf "$tmp"' EXIT
failures=0
check() { # name expected_rc actual_rc
  if [[ $2 -ne $3 ]]; then
    echo "FAIL: $1 (expected rc=$2, got rc=$3)" >&2
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

make_layout() { # parent-dir
  mkdir -p "$1/main/doc" "$1/hardware-doc"
  git init -q "$1/main"
  git init -q "$1/hardware-doc"
}
run_init() { # main-dir
  (cd "$1" && REPO_ARCHIVE_ROOT="$tmp/no-archive" bash "$script")
}

# Refused link: doc/hardware is a regular file. The script must not
# exit 0 while its primary link is absent/wrong.
make_layout "$tmp/refused"
echo "not a symlink" >"$tmp/refused/main/doc/hardware"
run_init "$tmp/refused/main" >"$tmp/refused.out" 2>&1
check "refused doc/hardware link exits 1" 1 $?
if grep -q 'refusing to replace it' "$tmp/refused.out"; then
  echo "ok: refusal is named in output"
else
  echo "FAIL: refusal not named in output" >&2
  cat "$tmp/refused.out" >&2
  failures=$((failures + 1))
fi
if [[ -L $tmp/refused/main/doc/hardware ]]; then
  echo "FAIL: regular file was replaced by a symlink" >&2
  failures=$((failures + 1))
else
  echo "ok: regular file left untouched"
fi

# Happy path: link is created, resolves to the sibling checkout, and
# a re-run is a successful no-op.
make_layout "$tmp/happy"
run_init "$tmp/happy/main" >"$tmp/happy.out" 2>&1
check "happy path exits 0" 0 $?
if [[ -L $tmp/happy/main/doc/hardware && -d $tmp/happy/main/doc/hardware ]]; then
  echo "ok: doc/hardware symlink resolves"
else
  echo "FAIL: doc/hardware symlink missing or dangling" >&2
  cat "$tmp/happy.out" >&2
  failures=$((failures + 1))
fi
run_init "$tmp/happy/main" >"$tmp/happy2.out" 2>&1
check "re-run exits 0" 0 $?

# Argument contract still holds.
(cd "$tmp/happy/main" && bash "$script" --bogus) >"$tmp/arg.out" 2>&1
check "unexpected argument exits 2" 2 $?

if ((failures > 0)); then
  echo "hardware-doc-init.test: $failures failure(s)" >&2
  exit 1
fi
echo "hardware-doc-init.test: all checks passed"
