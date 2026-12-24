#!/usr/bin/env bash
# Build both production binaries, then exercise the same running app with both hosts.
# Use a Fleet runner with the ID/Atlas pinned toolchain and Bun; install Chromium below.
# Command line: no arguments.
set -euo pipefail
if (($# != 0)); then
    echo "usage: verify_hosts.sh" >&2
    exit 2
fi
repo=$(git rev-parse --show-toplevel)
app_dir="$repo/pkgs/id/apps/atlas-notes"
id_workspace="$repo/pkgs/id"
atlas_workspace="$repo/pkgs/atlas-search"
id_target=${ID_NOTES_ID_TARGET:-${CARGO_TARGET_DIR:-$id_workspace/target}}
atlas_target=${ID_NOTES_ATLAS_TARGET:-${CARGO_TARGET_DIR:-$atlas_workspace/target}}
# Resolve relative cache paths before changing working directory.
id_target=$(realpath -m "$id_target")
atlas_target=$(realpath -m "$atlas_target")
runtime=$(mktemp -d)
receipt_dir="${FLEET_OUTPUT_DIR:-$repo/target/fleet-output}/atlas-notes"
mkdir -p "$receipt_dir"
server_pid=""
log=""
cleanup() {
    if [[ -n "$server_pid" ]]; then
        kill "$server_pid" 2>/dev/null || true
        wait "$server_pid" 2>/dev/null || true
    fi
    if [[ -n "$log" ]]; then rm -f "$log"; fi
    rm -rf "$runtime"
}
trap cleanup EXIT
python3 "$app_dir/verify_citation.py"
python3 "$app_dir/verify_study.py"
python3 "$app_dir/verify_shelf.py"
(cd "$id_workspace" && cargo build --locked --target-dir "$id_target" -p id-core --bin id-atlas-notes)
(cd "$id_workspace" && cargo build --locked --target-dir "$id_target" -p id-directory --bin id-atlas-notes-access)
(cd "$atlas_workspace" && cargo build --locked --target-dir "$atlas_target" -p atlas-search --bin atlas-search)
id_binary="$id_target/debug/id-atlas-notes"
atlas_binary="$atlas_target/debug/atlas-search"
export ID_APPS_DIR="$id_workspace/apps"
export ID_ATLAS_NOTES_CONTRACT="$id_binary"
export ID_ATLAS_NOTES_ACCESS="$id_target/debug/id-atlas-notes-access"
python3 "$app_dir/verify_authored.py" "$id_binary" "$ID_ATLAS_NOTES_ACCESS"
python3 "$app_dir/verify_occurrences.py" "$id_binary" "$atlas_binary" "$runtime/duplicate-notes"
export ATLAS_NOTES_DUPLICATE_SCRIPT="$runtime/duplicate-notes/serve.py"
python3 "$app_dir/verify_policy.py" --binary "$id_binary" --atlas-binary "$atlas_binary"
python3 "$app_dir/verify_policy.py" --binary "$id_binary"
python3 "$app_dir/verify_grant.py" --binary "$id_binary" --access-binary "$id_target/debug/id-atlas-notes-access" --session-atlas-binary "$atlas_binary" --receipt "$receipt_dir/terminal-receipt.json"
log=$(mktemp)
"$id_binary" --port 0 --session-atlas-binary "$atlas_binary" --access-binary "$id_target/debug/id-atlas-notes-access" --state "$runtime/host-grants.json" >"$log" &
server_pid=$!
for ((i=0; i<200; i++)); do
    if ! kill -0 "$server_pid" 2>/dev/null; then cat "$log"; exit 1; fi
    if rg -q 'http://127\.0\.0\.1:' "$log"; then break; fi
    sleep 0.1
done
cat "$log"
base_url=$(sed -nE 's|.*(http://127\.0\.0\.1:[0-9]+)/atlas-notes.*|\1|p' "$log" | head -n 1)
test -n "$base_url"
python3 "$app_dir/stdio/verify_session.py" --binary "$id_binary" --port "${base_url##*:}"
cd "$id_workspace/e2e"
python3 -I atlas-notes/test_basic_html.py
bun install --frozen-lockfile
# Keep Playwright's CDN download on Node's TLS implementation.
node ./node_modules/@playwright/test/cli.js install --with-deps chromium
export ATLAS_NOTES_BASE_URL="$base_url"
export ATLAS_NOTES_BROWSER_RECEIPT="$receipt_dir/browser-receipt.json"
export ATLAS_NOTES_SESSION_ATLAS="$atlas_binary"
export ATLAS_NOTES_SERVICE_SCRIPT="$app_dir/serve.py"
bun ./node_modules/@playwright/test/cli.js test -c atlas-notes.config.ts
