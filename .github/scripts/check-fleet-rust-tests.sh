#!/usr/bin/env bash
# Fleet Rust test wiring checker (#8941).
#
# The contract: the fleet.rust row of .github/test-suite-registry.json
# counts as covered only while all of these agree —
#   1. .github/workflows/fleet-rust-tests.yml exists, is basic-tier,
#      and runs on its nightly schedule against main and on
#      workflow_dispatch — and declares no pull_request trigger
#      (main-only CI policy, .github/ci-policy.md, 2026-11-13; nightly
#      instead of per-push, owner ruling 2026-11-16);
#   2. its test step runs the locked workspace test command with the
#      toolchain channel pinned in pkgs/fleet/rust-toolchain.toml;
#   3. the registry row fleet.rust is status "mapped" and names this
#      workflow as its venue;
#   4. .github/ci-policy.md carries the fleet-rust-tests tier row;
#   5. its installed toolchain is checked against the ID rust-toolchain.toml
#      without RUSTUP_TOOLCHAIN or a rustup directory override (#25429).
#   6. the same CI leg runs a live read-only `fleet ci status` smoke.
# A disagreement fails, naming the broken leg.
#
# Usage: check-fleet-rust-tests.sh [ROOT]   (default: repo root)
set -euo pipefail

if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && { [ -z "$1" ] || [ ! -d "$1" ]; }; }; then
  echo "usage: check-fleet-rust-tests.sh [ROOT]" >&2
  exit 2
fi

# Resolve symlinks before anchoring (#24089): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [ "$#" -eq 1 ]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [ -z "$script_path" ] || [ ! -f "$script_path" ]; then
    printf 'check-fleet-rust-tests: usage error: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi
WF="$ROOT/.github/workflows/fleet-rust-tests.yml"
POLICY="$ROOT/.github/ci-policy.md"
REGISTRY="$ROOT/.github/test-suite-registry.json"
TOOLCHAIN="$ROOT/pkgs/fleet/rust-toolchain.toml"
MANIFEST="$ROOT/pkgs/fleet/Cargo.toml"
RUSTUP_CHECK="$ROOT/.github/scripts/check-root-rustup-toolchain.sh"
RUSTUP_TEST="$ROOT/.github/scripts/check-root-rustup-toolchain.test.sh"

fail=0
err() {
  echo "::error::fleet-rust-tests contract: $1"
  fail=1
}

for f in "$WF" "$POLICY" "$REGISTRY" "$TOOLCHAIN" "$MANIFEST" "$RUSTUP_CHECK" "$RUSTUP_TEST"; do
  if [ ! -f "$f" ]; then
    err "required file missing: ${f#"$ROOT"/}"
  fi
done
if [ "$fail" -ne 0 ]; then
  exit 1
fi

# 1. Triggers and tier shape. Main-only CI policy (2026-11-13): the
# workflow runs against main only; a pull_request trigger is a
# contract violation, not a requirement. Since the nightly ruling
# (2026-11-16, ci-policy.md "Nightly main CI") it runs on a nightly
# schedule rather than on every push, so the schedule is the
# required trigger and a nightly run covers the whole tree (no path
# filter applies).
for trigger in schedule workflow_dispatch; do
  if ! grep -qE "^  ${trigger}:" "$WF"; then
    err "workflow does not declare the ${trigger} trigger"
  fi
done
for trigger in pull_request pull_request_target merge_group; do
  if grep -qE "^  ${trigger}:" "$WF"; then
    err "workflow declares the ${trigger} trigger - main-only CI policy forbids PR triggers"
  fi
done
if ! grep -qE '^    - cron: "[^"]+"' "$WF"; then
  err "workflow schedule declares no cron line — the nightly run would never fire"
fi
# Anchored to the job name line: a comment or echo carrying the
# basic-tier string must not certify the tier (#23870).
if ! grep -qE '^[[:space:]]*name: "?basic: fleet Rust workspace tests"?[[:space:]]*$' "$WF"; then
  err "job display name lost its basic-tier prefix ('basic: fleet Rust workspace tests')"
fi

# 2. The locked workspace test command, with the pinned toolchain.
channel_count="$(grep -cE '^channel = "[^"]*"' "$TOOLCHAIN" || true)"
channel="$(sed -n 's/^channel = "\([^"]*\)".*/\1/p' "$TOOLCHAIN" | head -1)"
if [ "$channel_count" -gt 1 ]; then
  # Duplicate pins contradict each other; picking the first silently
  # certifies a toolchain the file does not unambiguously name (#23767).
  err "rust-toolchain.toml declares $channel_count channel lines; exactly one pin is allowed"
  channel=""
elif [ -z "$channel" ]; then
  err "could not read the toolchain channel from pkgs/fleet/rust-toolchain.toml"
else
  channel_re="${channel//./\\.}"
  # Anchored to actual run: step lines (#23870): the command surviving
  # only in a shell comment (run: echo hi # cargo ...) runs no tests.
  if ! grep -qE "^[[:space:]]*run: rustup toolchain install ${channel_re}([[:space:]]|$)" "$WF"; then
    err "workflow does not install the pinned toolchain (${channel}) from rust-toolchain.toml"
  fi
  if ! grep -qE "^[[:space:]]*run: cargo \\+${channel_re} test --manifest-path pkgs/fleet/Cargo\\.toml --workspace --all-targets --locked[[:space:]]*$" "$WF"; then
    err "workflow test step is not the locked workspace command (cargo +${channel} test --manifest-path pkgs/fleet/Cargo.toml --workspace --all-targets --locked)"
  fi
fi

# 6. The full CI leg exercises the new read-only status command against the
# live repository after the workspace tests have built the binary.
if ! grep -qE '^[[:space:]]+cargo \+[^[:space:]]+ run --manifest-path pkgs/fleet/Cargo\.toml -p fleet -- ci status --repo developing-today/code --json --allow-fail > /tmp/fleet-ci-status\.json$' "$WF"; then
  err "workflow lacks the live fleet ci status smoke command"
fi
if ! grep -qF 'assert rows, "fleet ci status returned no workflows"' "$WF"; then
  err "workflow live fleet ci status smoke does not assert non-empty workflow output"
fi
if ! grep -qF '"gh", "run", "view"' "$WF" || ! grep -qF 'assert live["databaseId"] == run["id"] and live["conclusion"] == run["conclusion"]' "$WF"; then
  err "workflow live fleet ci status smoke does not compare its newest run with gh run view"
fi
if ! grep -qF 'FLEET_GH_RAW: "1"' "$WF" || ! grep -qF 'GH_TOKEN: ${{ github.token }}' "$WF"; then
  err "workflow live fleet ci status smoke lacks its read-only GitHub token route"
fi

# 5. The root-toolchain provenance contract is part of the installed Rust
# workflow, after rustup installs the pinned toolchain and in the same CI
# path that runs the Rust workspace tests.
if ! grep -qE '^[[:space:]]*-[[:space:]]*name: Check ID rustup toolchain provenance \(#25429\)$' "$WF"; then
  err "workflow lacks the named root rustup provenance preflight (#25429)"
fi
install_line="$(grep -nE '^[[:space:]]*run: rustup toolchain install [^[:space:]]+ --profile minimal[[:space:]]*$' "$WF" | head -1 | cut -d: -f1 || true)"
check_line="$(grep -nE '^[[:space:]]*run: bash \.github/scripts/check-root-rustup-toolchain\.sh[[:space:]]*$' "$WF" | head -1 | cut -d: -f1 || true)"
if [ -z "$install_line" ] || [ -z "$check_line" ] || [ "$check_line" -le "$install_line" ]; then
  err "root rustup provenance preflight must run after installing the pinned toolchain"
fi
if ! grep -qE '^[[:space:]]*bash \.github/scripts/check-root-rustup-toolchain\.test\.sh[[:space:]]*$' "$WF"; then
  err "workflow contract step does not run the root rustup provenance fixture tests"
fi

# 3 + 4. Registry row and policy row agree with the workflow.
python3 - "$REGISTRY" <<'PYEOF' || err "registry row fleet.rust is not mapped to .github/workflows/fleet-rust-tests.yml"
import json
import sys

# Misshapen registry = named failure, never a traceback (#23767).
def no_duplicate_keys(pairs):
    # Duplicate keys last-win in plain json.load, so a row saying
    # "status":"unmapped","status":"mapped" would certify a mapping
    # the file does not unambiguously name (#23870; same class as the
    # duplicate toolchain channel in #23767).
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate key {key!r} in registry JSON")
        obj[key] = value
    return obj


try:
    with open(sys.argv[1]) as fh:
        registry = json.load(fh, object_pairs_hook=no_duplicate_keys)
except Exception as exc:
    print(f"registry is not readable JSON: {exc}", file=sys.stderr)
    sys.exit(1)
if not isinstance(registry, dict) or not isinstance(registry.get("suites"), list):
    print("registry suites must be a list", file=sys.stderr)
    sys.exit(1)
rows = []
for suite in registry["suites"]:
    if not isinstance(suite, dict):
        print("registry suite rows must be objects", file=sys.stderr)
        sys.exit(1)
    if suite.get("id") == "fleet.rust":
        rows.append(suite)
if len(rows) != 1:
    sys.exit(1)
row = rows[0]
venue = row.get("venue")
if venue is not None and not isinstance(venue, dict):
    print("registry fleet.rust venue must be an object or null", file=sys.stderr)
    sys.exit(1)
venue = venue or {}
if row.get("status") != "mapped" or venue.get("workflow") != ".github/workflows/fleet-rust-tests.yml":
    sys.exit(1)
PYEOF
# Anchored to the tier table row (#23870): a comment or prose mention
# must not certify a deleted row.
if ! grep -qE '^\|[[:space:]]*fleet-rust-tests[[:space:]]*\|' "$POLICY"; then
  err "ci-policy.md names no tier row for fleet-rust-tests"
fi

if [ "$fail" -ne 0 ]; then
  echo "fleet-rust-tests contract: FAILED"
  exit 1
fi
echo "fleet-rust-tests contract: OK"
