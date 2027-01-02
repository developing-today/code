#!/usr/bin/env bash
# Use an already-built Nix store root with bin/id; no ID process is run.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/linux-install-oracle.sh"
root="${1:?pass a Nix store root with bin/id, e.g. coreutils}"
[ -x "$root/bin/id" ]
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
export ROOT="$root"
export MODE=partial
export TRACE="$tmp/trace"
cat >"$tmp/bin/nix-store" <<'SH'
#!/usr/bin/env bash
printf 'query\n' >>"$TRACE"
case "$MODE" in
  partial) printf '%s\n' "$ROOT"; exit 1 ;;
  empty) exit 0 ;;
  wrong) printf '/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-not-the-root\n' ;;
  invalid) printf '%s\n%s\n' "$ROOT" /tmp/invalid ;;
esac
SH
cat >"$tmp/bin/b3sum" <<'SH'
#!/usr/bin/env bash
printf 'a%.0s' {1..64}; printf '\n'
SH
cat >"$tmp/bin/tar" <<'SH'
#!/usr/bin/env bash
printf 'tar\n' >>"$TRACE"
exit 1
SH
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"
printf '\0asm' >"$tmp/module.wasm"
rev="$(printf 'a%.0s' {1..40})"
for mode in partial empty wrong invalid; do
  export MODE="$mode"
  status=0
  bash "$script" pack --store-path "$root" --rev "$rev" --module "$tmp/module.wasm" "$tmp/bundle-$mode" >"$tmp/log" 2>&1 || status=$?
  [ "$status" = 1 ] || {
    cat "$tmp/log"
    exit 1
  }
  [ ! -e "$tmp/bundle-$mode" ]
  case "$mode" in
  partial) grep -q 'closure query failed' "$tmp/log" ;;
  empty) grep -q 'empty closure' "$tmp/log" ;;
  wrong) grep -q 'closure omits root' "$tmp/log" ;;
  invalid) grep -q 'unexpected closure entry' "$tmp/log" ;;
  esac
done
[ "$(grep -c '^query$' "$TRACE")" = 4 ]
! grep -q '^tar$' "$TRACE"
echo 'linux-install-oracle-closure-test: ok'
