#!/usr/bin/env bash
# Contract and unit tests for .github/scripts/id-changed-checks.py.
# Oracle: verifies every path classification bucket, fail-closed compare JSON
# handling, file rename tracking, id-e2e-nightly mode, and the #3352 strict
# operator script argument contract (exit 2 on invalid CLI usage).
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
classifier="$script_dir/id-changed-checks.py"
all_checks_file="$script_dir/id-pr-checks.txt"

scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT

assert_usage_err() {
  local desc="$1"
  shift
  local rc=0
  local err=""
  err="$(python3 "$classifier" "$@" 2>&1 >/dev/null)" || rc=$?
  if [[ $rc -ne 2 ]]; then
    echo "FAIL [$desc]: expected exit 2, got $rc (output: $err)" >&2
    exit 1
  fi
  if [[ $err != *"usage error"* ]]; then
    echo "FAIL [$desc]: expected 'usage error' on stderr, got: $err" >&2
    exit 1
  fi
}

run_json() {
  python3 "$classifier" --all-checks-file "$all_checks_file" --json "$@"
}

assert_py() {
  local desc="$1"
  local json_payload="$2"
  local expr="$3"
  PAYLOAD="$json_payload" DESC="$desc" EXPR="$expr" python3 - <<'PY'
import json
import os
import sys

data = json.loads(os.environ["PAYLOAD"])
expr = os.environ["EXPR"]
desc = os.environ["DESC"]
if not eval(f"({expr})", {"__builtins__": {"set": set, "len": len, "bool": bool, "any": any, "all": all}}, {"d": data}):
    print(f"FAIL [{desc}]: assertion failed: {expr}\n  payload={json.dumps(data, indent=2)}", file=sys.stderr)
    sys.exit(1)
PY
}

# 1. Strict CLI argument contract (#3352)
assert_usage_err "unknown flag" --bogus-flag
assert_usage_err "unknown flag with value" --bogus-flag=123
assert_usage_err "stray positional" extra-positional
assert_usage_err "missing value for --scope" --scope
assert_usage_err "missing value for --compare-json" --compare-json
assert_usage_err "flag swallowed as value for --files-file" --files-file --json
assert_usage_err "empty --scope=" --scope=
assert_usage_err "invalid --scope value" --scope partial
assert_usage_err "invalid --mode value" --mode unknown
assert_usage_err "boolean flag with value" --json=true
assert_usage_err "boolean flag --files-stdin with value" --files-stdin=1
assert_usage_err "mutually exclusive inputs" --files-stdin --files-file "$scratch/x"
assert_usage_err "unknown check in --only-checks" --all-checks-file "$all_checks_file" --only-checks nope-check
assert_usage_err "flag swallowed as value for --only-checks (id-check)" --only-checks --json
assert_usage_err "flag swallowed as value for --only-checks (id-e2e-nightly)" --mode id-e2e-nightly --only-checks --json
assert_usage_err "empty --only-checks=" --only-checks=
assert_usage_err "whitespace-only --only-checks (id-check)" --only-checks "   "
assert_usage_err "whitespace-only --only-checks (id-e2e-nightly)" --mode id-e2e-nightly --only-checks "   "

# Help exits 0
python3 "$classifier" --help >/dev/null

# 2. Scope=full returns all 23 canonical matrix checks and all flags true
out="$(run_json --scope full)"
assert_py "scope=full" "$out" '
d["mode"] == "full"
and len(d["matrix_checks"]) == 23
and d["run_matrix"] is True
and d["run_warmup"] is True
and d["run_no_world"] is True
and d["run_lint_and_static"] is True
and d["run_source_contracts"] is True
and d["run_world_snapshot_arm64"] is True
and d["run_native_formats"] is True
and d["run_firmware_host"] is True
and d["run_atlas_notes_hosts"] is True
and d["run_app_browsers"] is True
'

# 3. Docs-only under pkgs/id/
out="$(printf 'pkgs/id/README.md\npkgs/id/book/src/intro.md\npkgs/id/thoughts/notes.txt\n' | run_json --files-stdin)"
assert_py "docs-only" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_no_world"] is False
and d["run_lint_and_static"] is True
and d["run_source_contracts"] is False
and d["run_world_snapshot_arm64"] is False
and d["run_native_formats"] is False
and d["run_firmware_host"] is False
and d["run_atlas_notes_hosts"] is False
and d["run_app_browsers"] is False
'

# 4. Kitty fixture under doc/ is NOT docs-only
out="$(printf 'pkgs/id/doc/kitty-disambiguate-v1-fixtures.json\n' | run_json --files-stdin)"
assert_py "kitty-fixture" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["roc-test"]
and d["run_matrix"] is True
and d["run_warmup"] is False
and d["run_lint_and_static"] is True
and d["run_no_world"] is False
'

# 5. Roc apps-only (atlas-notes vs meeting-planner vs generic app)
out="$(printf 'pkgs/id/apps/atlas-notes/main.roc\n' | run_json --files-stdin)"
assert_py "roc-app-atlas-notes" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["roc-test"]
and d["run_matrix"] is True
and d["run_warmup"] is False
and d["run_source_contracts"] is True
and d["run_lint_and_static"] is True
and d["run_atlas_notes_hosts"] is True
and d["run_app_browsers"] is False
and d["run_no_world"] is False
'

out="$(printf 'pkgs/id/apps/study/main.roc\n' | run_json --files-stdin)"
assert_py "roc-app-study" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["roc-test"]
and d["run_warmup"] is False
and d["run_atlas_notes_hosts"] is False
and d["run_app_browsers"] is True
'

# 6. Roc packages-only includes roc-examples (which needs Cargo warmup)
out="$(printf 'pkgs/id/packages/id-foundation/Duration.roc\n' | run_json --files-stdin)"
assert_py "roc-packages" "$out" '
d["mode"] == "filtered"
and set(d["matrix_checks"]) == {"roc-test", "roc-examples"}
and d["run_matrix"] is True
and d["run_warmup"] is True
and d["run_source_contracts"] is True
and d["run_lint_and_static"] is True
and d["run_app_browsers"] is True
and d["run_atlas_notes_hosts"] is True
and d["run_no_world"] is False
'

# 7. Web-only includes lint-and-static, source-contracts, build, release
out="$(printf 'pkgs/id/web/src/app.ts\n' | run_json --files-stdin)"
assert_py "web-only" "$out" '
d["mode"] == "filtered"
and set(d["matrix_checks"]) == {"build", "release"}
and d["run_matrix"] is True
and d["run_warmup"] is True
and d["run_lint_and_static"] is True
and d["run_source_contracts"] is True
and d["run_no_world"] is False
and d["run_app_browsers"] is False
'

# 8. E2E-only triggers lint-and-static + app-browsers + atlas-notes-hosts, skips matrix/warmup
out="$(printf 'pkgs/id/e2e/tests/basic.spec.ts\n' | run_json --files-stdin)"
assert_py "e2e-only" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_lint_and_static"] is True
and d["run_app_browsers"] is True
and d["run_atlas_notes_hosts"] is True
'

# 9. id-explorer web modules trigger lint-and-static only
out="$(printf 'pkgs/id-explorer/graph/pack.mjs\n' | run_json --files-stdin)"
assert_py "id-explorer-web" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_lint_and_static"] is True
'

# 10. Isolated leaf crates
out="$(printf 'pkgs/id/crates/id-bevy-bridge/src/lib.rs\n' | run_json --files-stdin)"
assert_py "leaf-bevy-bridge" "$out" '
d["mode"] == "filtered"
and set(d["matrix_checks"]) == {"test-bevy-bridge", "test-bevy-presenter"}
and d["run_warmup"] is True
and d["run_no_world"] is False
and d["run_lint_and_static"] is True
'

out="$(printf 'pkgs/id/crates/id-native-shell/src/main.rs\n' | run_json --files-stdin)"
assert_py "leaf-native-shell" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["test-native-shell"]
and d["run_no_world"] is False
'

out="$(printf 'pkgs/id/firmware/src/lib.rs\n' | run_json --files-stdin)"
assert_py "leaf-firmware" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_firmware_host"] is True
and d["run_lint_and_static"] is True
'

out="$(printf 'pkgs/id/examples/flock-rapier/src/main.rs\n' | run_json --files-stdin)"
assert_py "leaf-flock-example" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["test-rust-examples"]
and d["run_warmup"] is False
and d["run_no_world"] is False
'

out="$(printf 'pkgs/id/examples/rust-counter/src/lib.rs\n' | run_json --files-stdin)"
assert_py "leaf-rust-counter" "$out" '
d["mode"] == "filtered"
and set(d["matrix_checks"]) == {"rust-counter-wasm", "test-rust-examples"}
and d["run_no_world"] is False
'

# 11. Leaf crate Cargo.toml forces full (build.rs reads crates/*/Cargo.toml)
out="$(printf 'pkgs/id/crates/id-native-shell/Cargo.toml\n' | run_json --files-stdin)"
assert_py "leaf-crate-cargo-toml-full" "$out" '
d["mode"] == "full" and len(d["matrix_checks"]) == 23
'

# 12. Core Rust skips roc-test, test-rust-examples, test-bevy-bridge
out="$(printf 'pkgs/id/src/main.rs\n' | run_json --files-stdin)"
assert_py "core-rust-src" "$out" '
d["mode"] == "filtered"
and "cargo-check" in d["matrix_checks"]
and "test-unit" in d["matrix_checks"]
and "test-native-shell" in d["matrix_checks"]
and "roc-test" not in d["matrix_checks"]
and "test-rust-examples" not in d["matrix_checks"]
and "test-bevy-bridge" not in d["matrix_checks"]
and d["run_no_world"] is True
and d["run_world_snapshot_arm64"] is True
and d["run_firmware_host"] is True
and d["run_native_formats"] is True
and d["run_atlas_notes_hosts"] is False
and d["run_app_browsers"] is False
'

# 13. Unrelated monorepo files only -> skip all heavy jobs
out="$(printf 'pkgs/mcpx/main.go\npkgs/fleet/README.md\n' | run_json --files-stdin)"
assert_py "unrelated-monorepo" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_no_world"] is False
and d["run_lint_and_static"] is False
and d["run_source_contracts"] is False
and d["run_world_snapshot_arm64"] is False
and d["run_native_formats"] is False
and d["run_firmware_host"] is False
and d["run_atlas_notes_hosts"] is False
and d["run_app_browsers"] is False
'

# 14. Global trigger and unrecognized pkgs/id/ path both fail-closed to full
out="$(printf 'pkgs/id/flake.nix\n' | run_json --files-stdin)"
assert_py "global-flake-nix" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

out="$(printf 'pkgs/id/some-new-dir/foo.txt\n' | run_json --files-stdin)"
assert_py "unknown-pkgs-id-path" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23 and "unrecognized" in d["reason"]'

# 15. --only-checks handles canonical, aliases, and lint checks
out="$(run_json --only-checks "roc-test,test-rust-examples")"
assert_py "no-shared-cargo-consumer" "$out" '
d["run_matrix"] is True
and set(d["matrix_checks"]) == {"roc-test", "test-rust-examples"}
and d["run_warmup"] is False
'

out="$(run_json --only-checks "roc-test")"
assert_py "only-checks-roc-test" "$out" '
d["mode"] == "only-checks"
and d["matrix_checks"] == ["roc-test"]
and d["run_matrix"] is True
and d["run_warmup"] is False
and d["run_lint_and_static"] is False
'

out="$(run_json --only-checks "clippy-native-shell,cargo-fmt-check")"
assert_py "only-checks-alias-and-lint" "$out" '
d["mode"] == "only-checks"
and d["matrix_checks"] == ["test-native-shell"]
and d["run_matrix"] is True
and d["run_warmup"] is True
and d["run_lint_and_static"] is True
'

# 16. --compare-json: valid ahead + rename (previous_filename)
cat >"$scratch/rename.json" <<'JSON'
{
  "status": "ahead",
  "files": [
    {
      "filename": "pkgs/id/README.md",
      "previous_filename": "pkgs/id/crates/id-tui-shell/src/old.rs"
    }
  ]
}
JSON
out="$(run_json --compare-json "$scratch/rename.json")"
assert_py "compare-rename" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == ["test-tui-shell"]
and d["run_lint_and_static"] is True
'

# 17. --compare-json: identical with 0 files -> idle skip
cat >"$scratch/identical.json" <<'JSON'
{"status": "identical", "files": []}
JSON
out="$(run_json --compare-json "$scratch/identical.json")"
assert_py "compare-identical" "$out" '
d["mode"] == "filtered"
and d["run_matrix"] is False
and d["run_lint_and_static"] is False
'

# 18. --compare-json fail-closed cases: malformed, non-dict, null files, diverged, behind, >=300
printf '{not json' >"$scratch/bad.json"
out="$(run_json --compare-json "$scratch/bad.json")"
assert_py "compare-malformed" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

printf '["not", "dict"]' >"$scratch/list.json"
out="$(run_json --compare-json "$scratch/list.json")"
assert_py "compare-non-dict" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

printf '{"status":"ahead","files":null}' >"$scratch/null-files.json"
out="$(run_json --compare-json "$scratch/null-files.json")"
assert_py "compare-null-files" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

printf '{"status":"diverged","files":[]}' >"$scratch/diverged.json"
out="$(run_json --compare-json "$scratch/diverged.json")"
assert_py "compare-diverged" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

printf '{"status":"behind","files":[]}' >"$scratch/behind.json"
out="$(run_json --compare-json "$scratch/behind.json")"
assert_py "compare-behind" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'

python3 - <<'PY' >"$scratch/trunc300.json"
import json
print(json.dumps({
    "status": "ahead",
    "files": [{"filename": f"pkgs/mcpx/f{i}.go"} for i in range(300)],
}))
PY
out="$(run_json --compare-json "$scratch/trunc300.json")"
assert_py "compare-truncated-300" "$out" 'd["mode"] == "full" and "300" in d["reason"]'

# 19. id-e2e-nightly mode
out="$(printf 'pkgs/id/README.md\npkgs/mcpx/main.go\n' | python3 "$classifier" --mode id-e2e-nightly --json --files-stdin)"
assert_py "e2e-nightly-skip-docs-and-unrelated" "$out" 'd["mode"] == "filtered" and d["run_e2e"] is False'

out="$(printf 'pkgs/id/src/main.rs\n' | python3 "$classifier" --mode id-e2e-nightly --json --files-stdin)"
assert_py "e2e-nightly-run-id-code" "$out" 'd["mode"] == "filtered" and d["run_e2e"] is True'

out="$(printf 'pkgs/id-explorer/graph/pack.mjs\n' | python3 "$classifier" --mode id-e2e-nightly --json --files-stdin)"
assert_py "e2e-nightly-run-explorer" "$out" 'd["mode"] == "filtered" and d["run_e2e"] is True'

out="$(python3 "$classifier" --mode id-e2e-nightly --json --compare-json "$scratch/diverged.json")"
assert_py "e2e-nightly-fail-closed-diverged" "$out" 'd["mode"] == "full" and d["run_e2e"] is True'

out="$(python3 "$classifier" --mode id-e2e-nightly --json --scope full)"
assert_py "e2e-nightly-scope-full" "$out" 'd["mode"] == "full" and d["run_e2e"] is True'

# 20. Finding 3: unrecognized workspace crate fails closed to full; known core crate stays filtered
out="$(printf 'pkgs/id/crates/brand-new-crate/src/lib.rs\n' | run_json --files-stdin)"
assert_py "unknown-workspace-crate-fail-closed" "$out" '
d["mode"] == "full"
and len(d["matrix_checks"]) == 23
and "unrecognized workspace crate" in d["reason"]
'

out="$(printf 'pkgs/id/crates/id-bridge-irc/src/lib.rs\n' | run_json --files-stdin)"
assert_py "known-non-leaf-core-crate-filtered" "$out" '
d["mode"] == "filtered"
and "test-unit" in d["matrix_checks"]
and "roc-test" not in d["matrix_checks"]
and d["run_firmware_host"] is False
and d["run_atlas_notes_hosts"] is False
'

# 21. Finding 5b: Roc example apps (tic-tac-toe, space-invaders, checkers, loomdeep) trigger roc-examples
for app in tic-tac-toe space-invaders checkers loomdeep; do
  out="$(printf 'pkgs/id/apps/%s/program/main.roc\n' "$app" | run_json --files-stdin)"
  assert_py "roc-example-app-$app" "$out" '
d["mode"] == "filtered"
and set(d["matrix_checks"]) == {"roc-test", "roc-examples"}
and d["run_warmup"] is True
'
done

# 22. Finding 5c: pkgs/id/contract/ triggers test-native-shell, test-tui-shell, test-hw-shell
out="$(printf 'pkgs/id/contract/shell-contract.v1.json\n' | run_json --files-stdin)"
assert_py "contract-triggers-shells" "$out" '
d["mode"] == "filtered"
and "test-native-shell" in d["matrix_checks"]
and "test-tui-shell" in d["matrix_checks"]
and "test-hw-shell" in d["matrix_checks"]
and d["run_no_world"] is True
'

# 23. Finding 5d: transitive id deps trigger downstream shells and firmware-host
for crate in id-cli id-currency-registry id-render id-platform-html id-platform-gopher id-platform-gemini id-web id-store-postgres id-store id-events id-sync id-groups id-worlds id-directory id-grants; do
  out="$(printf 'pkgs/id/crates/%s/src/lib.rs\n' "$crate" | run_json --files-stdin)"
  assert_py "transitive-id-dep-$crate" "$out" '
d["mode"] == "filtered"
and "test-native-shell" in d["matrix_checks"]
and "test-tui-shell" in d["matrix_checks"]
and "test-hw-shell" in d["matrix_checks"]
and "test-android-remote" in d["matrix_checks"]
and d["run_firmware_host"] is True
'
done

# 24. Finding 5e: atlas-notes-hosts triggers on id-core, id-directory (and transitive deps), and pkgs/atlas-search/
for crate in id-core id-directory id-caps id-events id-grants id-sync id-store id-wire; do
  out="$(printf 'pkgs/id/crates/%s/src/lib.rs\n' "$crate" | run_json --files-stdin)"
  assert_py "atlas-notes-dep-$crate" "$out" '
d["mode"] == "filtered"
and d["run_atlas_notes_hosts"] is True
'
done

out="$(printf 'pkgs/atlas-search/src/main.rs\n' | run_json --files-stdin)"
assert_py "atlas-search-triggers-atlas-notes-hosts" "$out" '
d["mode"] == "filtered"
and d["matrix_checks"] == []
and d["run_matrix"] is False
and d["run_warmup"] is False
and d["run_atlas_notes_hosts"] is True
and d["run_lint_and_static"] is False
'

# 25. Finding 6: non-UTF-8 bytes in --compare-json or --files-file fail closed cleanly (exit 0, mode=full)
printf '\xff\xfe\x00\x01' >"$scratch/non-utf8.bin"

out="$(run_json --compare-json "$scratch/non-utf8.bin")"
assert_py "compare-json-non-utf8-fail-closed" "$out" '
d["mode"] == "full"
and len(d["matrix_checks"]) == 23
and "unreadable" in d["reason"]
'

out="$(run_json --files-file "$scratch/non-utf8.bin")"
assert_py "files-file-non-utf8-fail-closed" "$out" '
d["mode"] == "full"
and len(d["matrix_checks"]) == 23
and "unreadable" in d["reason"]
'

out="$(python3 "$classifier" --mode id-e2e-nightly --json --compare-json "$scratch/non-utf8.bin")"
assert_py "e2e-compare-json-non-utf8-fail-closed" "$out" '
d["mode"] == "full"
and d["run_e2e"] is True
and "unreadable" in d["reason"]
'

out="$(python3 "$classifier" --mode id-e2e-nightly --json --files-file "$scratch/non-utf8.bin")"
assert_py "e2e-files-file-non-utf8-fail-closed" "$out" '
d["mode"] == "full"
and d["run_e2e"] is True
and "unreadable" in d["reason"]
'

# 26. Catalog metadata alone is a source contract. Both shell checks also
#     consume the packaged cartridge closure, including the Genesis .md ROM.
for path in pkgs/id-explorer/src/packaged.json pkgs/id-explorer/platforms/test/system-registry.test.mjs; do
  out="$(printf '%s\n' "$path" | run_json --files-stdin)"
  assert_py "sibling-source-only-$path" "$out" '
d["run_source_contracts"] is True
and d["run_lint_and_static"] is True
and d["run_warmup"] is False
'
done
for path in pkgs/id-explorer/platforms/adapters/chip8.mjs \
  pkgs/id-explorer/platforms/notices/THIRD_PARTY_NOTICES.md \
  pkgs/id-explorer/platforms/fixtures/genesis/homebrew.md \
  pkgs/id-explorer/src/board-specs.mjs pkgs/id-explorer/store/icon.svg \
  pkgs/id-explorer/system/system.mjs; do
  out="$(printf '%s\n' "$path" | run_json --files-stdin)"
  assert_py "sibling-source-contracts-$path" "$out" '
d["run_source_contracts"] is True
and d["run_lint_and_static"] is True
and d["run_warmup"] is True
and set(d["matrix_checks"]) == {"test-native-shell", "test-tui-shell"}
'
  out="$(printf '%s\n' "$path" | python3 "$classifier" --mode id-e2e-nightly --json --files-stdin)"
  assert_py "sibling-nightly-$path" "$out" 'd["run_e2e"] is True'
done

# Oracle: each path in the packaged runtime file list independently selects
# both presenter suites. This activates when the shell packaging is present.
python3 -I -B - "$classifier" <<'PY'
import runpy
import sys
from pathlib import Path

script = Path(sys.argv[1])
api = runpy.run_path(str(script))
inventory = script.parents[2] / "pkgs/id/cartridges/assets.txt"
if inventory.exists():
    checks = api["compute_canonical_matrix"](api["load_all_checks"](api["default_all_checks_path"]()))
    entries = inventory.read_text(encoding="utf-8").splitlines()
    if not entries:
        raise SystemExit("empty shell asset inventory")
    for entry in entries:
        paths = ["pkgs/id-explorer/" + entry]
        plan = api["classify_id_check"](paths, checks)
        if not {"test-native-shell", "test-tui-shell"}.issubset(plan["matrix_checks"]):
            raise SystemExit(f"shell checks missing for {entry}")
        if not api["classify_id_e2e_nightly"](paths)["run_e2e"]:
            raise SystemExit(f"nightly checks missing for {entry}")
    print(f"verified both shell checks and nightly for {len(entries)} assets")
PY

# 27. Missing rename sources and unknown change kinds must not hide
#     a deleted ID input behind an unrelated destination.
for kind in copied renamed unexpected; do
  printf '{"status":"ahead","files":[{"filename":"outside.txt","status":"%s"}]}' "$kind" >"$scratch/unsafe.json"
  out="$(run_json --compare-json "$scratch/unsafe.json")"
  assert_py "unsafe-comparison-$kind" "$out" 'd["mode"] == "full" and len(d["matrix_checks"]) == 23'
  out="$(python3 "$classifier" --mode id-e2e-nightly --json --compare-json "$scratch/unsafe.json")"
  assert_py "unsafe-comparison-nightly-$kind" "$out" 'd["mode"] == "full" and d["run_e2e"] is True'
done
printf '{"status":"identical","files":[{"filename":"outside.txt"}]}' >"$scratch/contradiction.json"
out="$(run_json --compare-json "$scratch/contradiction.json")"
assert_py "inconsistent-comparison" "$out" 'd["mode"] == "full"'

for crate in id-store-postgres id-import-local; do
  out="$(printf 'pkgs/id/crates/%s/tests/contract.rs\n' "$crate" | run_json --files-stdin)"
  assert_py "native-contracts-$crate" "$out" 'd["run_native_formats"] is True'
done

# 28. A selected direct job must run on either event and its result must
#     gate the aggregate. The classifier, not the event name, is the oracle.
python3 - "$script_dir/../workflows/id-check.yml" <<'PY'
import re
import sys
from pathlib import Path

workflow = Path(sys.argv[1]).read_text()
for name in ("native-formats", "firmware-host", "atlas-notes-hosts", "app-browsers"):
    flag = name.replace("-", "_")
    block = workflow.split(f"\n  {name}:\n", 1)[1]
    block = re.split(r"\n  [\w-]+:\n", block, maxsplit=1)[0]
    condition = f"needs.guard.outputs.run_{flag} == 'true'"
    if "    if: " + condition not in block.splitlines():
        raise SystemExit(f"{name} is not gated by the classifier on both events")
    expected = "RUN_" + flag.upper() + ": " + "$" + "{{ " + condition + " }}"
    if expected not in (line.strip() for line in workflow.splitlines()):
        raise SystemExit(f"{name} not required in the aggregate")
PY

echo "id-changed-checks.test.sh: all cases passed"
