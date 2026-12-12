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
  local desc="$1"; shift
  local status=0
  timeout 5 bash "$dir/cf-worker-version-release.sh" "$@" >/dev/null 2>&1 || status=$?
  if [[ $status -ne 2 ]]; then
    echo "FAIL: $desc (expected exit 2, got $status)" >&2; exit 1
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
[[ ! -e "$tmp/calls" ]] || { echo "FAIL: wrangler invoked on malformed args" >&2; exit 1; }
echo "cf-worker-version-release boundary cases passed"
