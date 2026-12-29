#!/usr/bin/env bash
# Run this opt-in oracle on a disposable Fleet Actions runner.
set -euo pipefail

if (($# == 0)); then
  set -- chromium webkit
fi
for browser in "$@"; do
  case "$browser" in
  chromium | webkit) ;;
  *)
    printf 'Unknown browser: %s\n' "$browser" >&2
    exit 2
    ;;
  esac
done

id_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
out="$(mktemp -d)"
trap 'rm -rf -- "$out"' EXIT
for runtime in /__e/node24/bin /__e/node22/bin /__e/node20/bin; do
  if [[ -x "$runtime/node" ]]; then
    export PATH="$runtime:$PATH"
    break
  fi
done
node --version
bun build "$id_root/web/src/world-form.ts" --target browser --outfile "$out/presenter.mjs"

cd "$id_root"
if ! cargo test --locked -p id-worlds --lib --no-run --message-format=json >"$out/cargo.json"; then
  jq -r 'select(.reason == "compiler-message" and .message.level == "error") | .message.rendered // .message.message' \
    "$out/cargo.json" >&2
  exit 1
fi
exe=$(jq -r 'select(.reason=="compiler-artifact" and .profile.test==true and .target.name=="id_worlds" and .executable!=null)|.executable' "$out/cargo.json" | tail -1)
test -x "$exe"
"$exe" form_retry_ --nocapture | tee "$out/actor"
grep -Fx ID_FORM_ABRUPT_HOST_RESTART_OK "$out/actor"
grep -Fx ID_FORM_SEPARATE_HOST_PROCESSES_OK "$out/actor"

cd e2e
bun install --frozen-lockfile
node node_modules/playwright/cli.js install --with-deps "$@"
for browser in "$@"; do
  node fixtures/form-browser-receiver.mjs "$out/presenter.mjs" "$exe" "$browser" | tee "$out/$browser"
  grep -Fx "ID_FORM_BROWSER_RECEIVER_OK=$browser" "$out/$browser"
  grep -Fx "ID_FORM_BROWSER_OFFLINE_RETRY_OK=$browser" "$out/$browser"
done
