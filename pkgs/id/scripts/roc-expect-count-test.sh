#!/usr/bin/env bash
# Verify the evidence gate with an isolated synthetic Roc CLI. No local build.
set -euo pipefail
root="$(dirname "$(readlink -f -- "$0")")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
touch "$work/fixture.roc"
PIN="$(cat "$root/nix/roc-version")"
export PIN
export PATH="$work/bin:$PATH"
export FIXTURE_OUTPUT="$work/output"

cat > "$work/bin/roc" <<'ROC'
#!/usr/bin/env bash
set -eu
case "$1" in
  version) printf '%s\n' "${FAKE_VERSION:-Roc compiler version $PIN}" ;;
  test) cat "$FIXTURE_OUTPUT"; exit "${FAKE_EXIT:-0}" ;;
  *) exit 2 ;;
esac
ROC
chmod +x "$work/bin/roc"

check() {
  bash "$root/scripts/roc-expect-count.sh" "$work/fixture.roc" "$1"
}

refuse() {
  if check "$1" > "$work/captured" 2>&1; then
    echo "unexpected success for $2" >&2
    exit 1
  fi
  if grep -Fq 'ROC_EXPECT_COUNT_OK=' "$work/captured"; then
    echo "unexpected success marker for $2" >&2
    exit 1
  fi
}

printf '%s\n' 'All (28) tests passed in 50.0 ms.' > "$FIXTURE_OUTPUT"
check 28 | grep -Fx 'ROC_EXPECT_COUNT_OK=28'
# A synthetically green compiler must not prove a missing or non-file target.
for target in "$work/missing.roc" "$work/bin"; do
  if bash "$root/scripts/roc-expect-count.sh" "$target" 28 > "$work/captured" 2>&1; then
    echo "unexpected success for a non-file target" >&2
    exit 1
  fi
  grep -Fxq 'roc-expect-count: target must be an existing local file' "$work/captured"
  if grep -Fq 'ROC_EXPECT_COUNT_OK=' "$work/captured"; then
    echo "unexpected success marker for a non-file target" >&2
    exit 1
  fi
done
refuse 27 "wrong count"
refuse 0 "zero expected"
FAKE_EXIT=1 refuse 28 "compiler exit failure"
FAKE_VERSION=wrong refuse 28 "unmatched compiler"
printf '%s\n' 'All (0) tests passed in 0.1 ms.' > "$FIXTURE_OUTPUT"
refuse 28 "zero observed"
printf '%s\n' 'fixture says All (28) tests passed' > "$FIXTURE_OUTPUT"
refuse 28 "similar log text"
printf '%s\n' 'All (28) tests passed in 50.0 ms.' 'All (28) tests passed in 37.1 ms.' > "$FIXTURE_OUTPUT"
refuse 28 "ambiguous summaries"
printf '%s\n' 'ROC_EXPECT_COUNT_NEGATIVE_CASES_OK'
