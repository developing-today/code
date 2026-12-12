#!/usr/bin/env bash
# Boundary oracle (#23755): malformed arguments exit 2 before wrangler
# is invoked. A recording wrangler stub proves no subprocess ran.
set -euo pipefail
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
printf '#!/usr/bin/env bash\necho called >>"%s/calls"\nexit 1\n' "$tmp" >"$tmp/wrangler"
chmod +x "$tmp/wrangler"
mkfifo "$tmp/fifo"
base=(--worker w --commit 0123456789abcdef0123456789abcdef01234567
  --health-url https://example.invalid --wrangler-bin "$tmp/wrangler"
  --curl-bin /bin/true --github-output "$tmp/out")
expect_usage() {
  local desc="$1"
  shift
  local status=0
  timeout 5 bash "$dir/cf-worker-version-release.sh" "$@" >/dev/null 2>&1 || status=$?
  if [[ $status -ne 2 ]]; then
    echo "FAIL: $desc (expected exit 2, got $status)" >&2
    exit 1
  fi
}
expect_usage "overflowing attempts" "${base[@]}" --attempts 18446744073709551617
expect_usage "overflowing delay" "${base[@]}" --delay-seconds 18446744073709551616
expect_usage "directory wrangler-bin" --worker w --commit 0123456789abcdef0123456789abcdef01234567 \
  --health-url https://example.invalid --wrangler-bin "$tmp" \
  --curl-bin /bin/true --github-output "$tmp/out"
expect_usage "FIFO github-output" --worker w --commit 0123456789abcdef0123456789abcdef01234567 \
  --health-url https://example.invalid --wrangler-bin "$tmp/wrangler" \
  --curl-bin /bin/true --github-output "$tmp/fifo"
expect_usage "missing github-output directory" --worker w --commit 0123456789abcdef0123456789abcdef01234567 \
  --health-url https://example.invalid --wrangler-bin "$tmp/wrangler" \
  --curl-bin /bin/true --github-output "$tmp/nope/out"
[[ ! -e "$tmp/calls" ]] || {
  echo "FAIL: wrangler invoked on malformed args" >&2
  exit 1
}
# Unguarded mktemp (#24118): empty mktemp results in the
# version-checker leg must fail closed naming mktemp, before
# `wrangler versions view` is invoked.
mkdir -p "$tmp/bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/mktemp"
chmod +x "$tmp/bin/mktemp"
cat >"$tmp/wrangler2" <<EOF2
#!/usr/bin/env bash
echo "\$*" >>"$tmp/calls2"
if [[ \$1 == deployments ]]; then
  echo '{"versions":[{"version_id":"11111111-1111-4111-8111-111111111111","percentage":100}]}'
  exit 0
fi
echo '{}'
exit 0
EOF2
chmod +x "$tmp/wrangler2"
printf 'checker\n' >"$tmp/checker.js"
status=0
PATH="$tmp/bin:$PATH" timeout 5 bash "$dir/cf-worker-version-release.sh" \
  --worker w --commit 0123456789abcdef0123456789abcdef01234567 \
  --health-url https://example.invalid --wrangler-bin "$tmp/wrangler2" \
  --curl-bin /bin/true --github-output "$tmp/out2" \
  --version-id 22222222-2222-4222-8222-222222222222 \
  --version-checker "$tmp/checker.js" >"$tmp/mktemp.out" 2>&1 || status=$?
if [[ $status -ne 1 ]]; then
  echo "FAIL: empty mktemp (expected exit 1, got $status)" >&2
  cat "$tmp/mktemp.out" >&2
  exit 1
fi
grep -q 'mktemp failed' "$tmp/mktemp.out" || {
  echo "FAIL: empty mktemp failure must name mktemp" >&2
  cat "$tmp/mktemp.out" >&2
  exit 1
}
if grep -q 'versions view' "$tmp/calls2"; then
  echo "FAIL: versions view invoked despite empty mktemp" >&2
  exit 1
fi
echo "cf-worker-version-release boundary cases passed"
