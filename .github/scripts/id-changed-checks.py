#!/usr/bin/env python3
"""Path-based check classifier for pkgs/id CI workflows (id-check.yml, id-e2e-nightly.yml).

Operator Script Argument Contract (#3352):
  Every CLI flag, value option, and positional is declared below and parsed
  strictly before any file I/O or classification runs. Unknown flags, stray
  positionals, unexpected values on boolean flags, mutually exclusive input
  combinations, invalid enum values, and present-but-valueless options exit 2
  with a usage error naming the offending argument.

Usage:
  id-changed-checks.py [OPTIONS]

Options:
  --all-checks-file <path>   Path to id-pr-checks.txt (default: .github/scripts/id-pr-checks.txt)
  --scope <auto|full>        Filtering scope (default: auto)
  --only-checks <csv>        Comma- or whitespace-separated explicit check names
  --files-file <path>        Newline-separated list of changed repo-relative paths
  --files-stdin              Read newline-separated changed repo-relative paths from stdin
  --compare-json <path>      GitHub REST API /compare/{base}...{head} JSON response
  --mode <id-check|id-e2e-nightly>
                             Output mode (default: id-check)
  --json                     Emit compact single-line JSON (default: pretty JSON)
  -h, --help                 Show this help message and exit 0
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

# Batched in the single `lint-and-static` job in id-check.yml.
LINT_AND_STATIC: frozenset[str] = frozenset(
    {
        "cargo-fmt-check",
        "rustfmt-check",
        "web-fmt-check",
        "prettier-check",
        "biome-check",
        "shellcheck-check",
        "shfmt-check",
        "statix-check",
        "taplo-check",
        "justfmt-check",
        "prod-lines-check",
        "just-recipes-drift",
        "build-sh-test",
        "just-recipes-alias-admission",
        "signed-world-services-contract",
        "web-lint",
        "test-web-unit",
        "test-web-typecheck",
    }
)

# Aliases that share identical derivations in pkgs/id/flake.nix.
CHECK_ALIASES: dict[str, str] = {
    "crash-gate-sweep": "crash-gate-sampled",
    "crash-gate-control": "crash-gate-sampled",
    "crash-gate-ingest": "crash-gate-sampled",
    "clippy-native-shell": "test-native-shell",
    "clippy-bevy-bridge": "test-bevy-bridge",
    "clippy-bevy-presenter": "test-bevy-presenter",
}

DEDUP_DROPPED: frozenset[str] = frozenset(CHECK_ALIASES.keys())

REQUIRED_CANONICAL_MATRIX: tuple[str, ...] = (
    "crash-gate-sampled",
    "test-native-shell",
    "test-bevy-bridge",
    "test-bevy-presenter",
)

# Global triggers: any change here forces fail-closed `full` mode.
GLOBAL_EXACT_FILES: frozenset[str] = frozenset(
    {
        "pkgs/id/flake.nix",
        "pkgs/id/flake.lock",
        "pkgs/id/nix-common.nix",
        "pkgs/id/default.nix",
        "pkgs/id/shell.nix",
        "pkgs/id/docs.nix",
        "pkgs/id/Cargo.toml",
        "pkgs/id/Cargo.lock",
        "pkgs/id/rust-toolchain.toml",
        "pkgs/id/justfile",
        "pkgs/id/just-recipes.json",
        "pkgs/id/build.rs",
        "pkgs/id/clippy.toml",
        "pkgs/id/rustfmt.toml",
        "pkgs/id/treefmt.toml",
        "pkgs/id/statix.toml",
        "pkgs/id/book.toml",
        ".github/workflows/id-check.yml",
        ".github/scripts/id-pr-checks.txt",
        ".github/scripts/check-id-pr-checks.sh",
        ".github/scripts/id-pr-checks-matrix.sh",
        ".github/scripts/id-changed-checks.py",
        ".github/scripts/id-native-linker.sh",
        ".github/scripts/check-crash-gate-coverage.sh",
        ".github/scripts/check-id-source-snapshot.sh",
    }
)

GLOBAL_PREFIXES: tuple[str, ...] = (
    "pkgs/id/nix/",
    "pkgs/id/vendor/",
    "pkgs/id/.cargo/",
    "pkgs/id/.config/",
    "pkgs/id/composition/",
)

KITTY_FIXTURE_PATHS: frozenset[str] = frozenset(
    {
        "doc/kitty-disambiguate-v1-fixtures.json",
        "pkgs/id/doc/kitty-disambiguate-v1-fixtures.json",
    }
)

ID_EXPLORER_WEB_PREFIXES: tuple[str, ...] = (
    "pkgs/id-explorer/graph/",
    "pkgs/id-explorer/player/",
    "pkgs/id-explorer/src/",
)


# These sibling files supply the Nix cartridge closure for both shell suites.
# Check this boundary against the packaged inventory in id-changed-checks.test.sh.
def is_cartridge_sibling(path: str) -> bool:
    return path.startswith(
        ("pkgs/id-explorer/platforms/", "pkgs/id-explorer/system/")
    ) or path in (
        "pkgs/id-explorer/src/board-specs.mjs",
        "pkgs/id-explorer/store/icon.svg",
    )


CORE_RUST_MATRIX_CHECKS: tuple[str, ...] = (
    "clippy-lint",
    "cargo-check",
    "doc",
    "build",
    "release",
    "test-unit",
    "test-crate-integration",
    "test-shard-0",
    "test-shard-1",
    "test-shard-2",
    "test-shard-3",
    "crash-gate-sampled",
    "shell-conformance",
    "rust-counter-wasm",
    "roc-examples",
)

# Isolated leaf workspace crates (verified against pkgs/id/crates/*/Cargo.toml).
LEAF_CRATES: dict[str, tuple[str, ...]] = {
    "id-bevy-bridge": ("test-bevy-bridge", "test-bevy-presenter"),
    "id-bevy-presenter": ("test-bevy-presenter",),
    "id-native-shell": ("test-native-shell",),
    "id-android-remote": ("test-android-remote",),
    "id-tui-shell": ("test-tui-shell",),
    "id-hw-shell": ("test-hw-shell",),
}

# Known non-leaf workspace crates under pkgs/id/crates/ (verified against ls pkgs/id/crates).
# Any crate under pkgs/id/crates/<crate>/ not in LEAF_CRATES | KNOWN_CORE_CRATES fails closed to full.
KNOWN_CORE_CRATES: frozenset[str] = frozenset(
    {
        "id-bridge-irc",
        "id-caps",
        "id-cli",
        "id-client",
        "id-config",
        "id-core",
        "id-currency-registry",
        "id-directory",
        "id-events",
        "id-grants",
        "id-groups",
        "id-import-atproto",
        "id-import-local",
        "id-import-notion",
        "id-pcap",
        "id-pg",
        "id-platform-gemini",
        "id-platform-gopher",
        "id-platform-html",
        "id-render",
        "id-store",
        "id-store-postgres",
        "id-sync",
        "id-transport-nats",
        "id-web",
        "id-wire",
        "id-worlds",
    }
)

# Crates that transitively feed the root `id` crate (and thus downstream shells & firmware).
ID_TRANSITIVE_CRATES: frozenset[str] = frozenset(
    {
        "id-core",
        "id-worlds",
        "id-caps",
        "id-sync",
        "id-store",
        "id-store-postgres",
        "id-events",
        "id-groups",
        "id-directory",
        "id-grants",
        "id-wire",
        "id-cli",
        "id-currency-registry",
        "id-render",
        "id-platform-html",
        "id-platform-gopher",
        "id-platform-gemini",
        "id-web",
    }
)

DOWNSTREAM_SHELL_TRIGGERS: frozenset[str] = ID_TRANSITIVE_CRATES

BEVY_PRESENTER_DEP_TRIGGERS: frozenset[str] = frozenset({"id-caps", "id-core"})
NATIVE_FORMATS_DEP_TRIGGERS: frozenset[str] = frozenset(
    {
        "id-wire",
        "id-pcap",
        "id-import-local",
        "id-store-postgres",
        "id-core",
        "id-sync",
        "id-caps",
        "id-events",
        "id-store",
        "id-grants",
    }
)
FIRMWARE_DEP_TRIGGERS: frozenset[str] = ID_TRANSITIVE_CRATES

# Crates built by pkgs/id/apps/atlas-notes/verify_hosts.sh (id-core, id-directory, and transitive deps).
ATLAS_NOTES_DEP_TRIGGERS: frozenset[str] = frozenset(
    {
        "id-core",
        "id-directory",
        "id-caps",
        "id-events",
        "id-grants",
        "id-sync",
        "id-store",
        "id-wire",
    }
)

# Roc apps rebuilt by pkgs/id/scripts/rebuild-roc-examples.sh (invoked by roc-examples).
ROC_EXAMPLE_APPS: tuple[str, ...] = (
    "pkgs/id/apps/tic-tac-toe/",
    "pkgs/id/apps/space-invaders/",
    "pkgs/id/apps/checkers/",
    "pkgs/id/apps/loomdeep/",
)

CORE_RUST_DIRS: tuple[str, ...] = (
    "pkgs/id/src/",
    "pkgs/id/tests/",
    "pkgs/id/benches/",
    "pkgs/id/contract/",
    "pkgs/id/fixtures/",
    "pkgs/id/test-data/",
    "pkgs/id/test-vectors/",
    "pkgs/id/proptest-regressions/",
)

COMPARE_API_TRUNCATION_LIMIT = 300
SAFE_COMPARE_STATUSES: frozenset[str] = frozenset({"ahead", "identical"})


class UsageError(Exception):
    """Raised on CLI argument contract violations (exit code 2)."""


def usage_text() -> str:
    return (
        "Usage: id-changed-checks.py [--all-checks-file <path>] "
        "[--scope auto|full] [--only-checks <csv>] "
        "[--files-file <path> | --files-stdin | --compare-json <path>] "
        "[--mode id-check|id-e2e-nightly] [--json] [-h|--help]"
    )


def parse_args(argv: list[str]) -> dict[str, Any]:
    """Strictly parse CLI arguments per #3352 before any I/O."""
    value_opts = {
        "--all-checks-file",
        "--scope",
        "--only-checks",
        "--files-file",
        "--compare-json",
        "--mode",
    }
    bool_opts = {"--files-stdin", "--json", "-h", "--help"}

    parsed: dict[str, Any] = {
        "all_checks_file": None,
        "scope": "auto",
        "only_checks": "",
        "files_file": None,
        "files_stdin": False,
        "compare_json": None,
        "mode": "id-check",
        "compact_json": False,
        "help": False,
    }

    i = 0
    n = len(argv)
    while i < n:
        arg = argv[i]
        if arg in bool_opts:
            if arg == "--files-stdin":
                parsed["files_stdin"] = True
            elif arg == "--json":
                parsed["compact_json"] = True
            elif arg in ("-h", "--help"):
                parsed["help"] = True
            i += 1
            continue

        if "=" in arg:
            opt, val = arg.split("=", 1)
            if opt in bool_opts:
                raise UsageError(f"boolean flag {opt} does not take a value: {arg!r}")
            if opt not in value_opts:
                raise UsageError(f"unknown option: {arg!r}")
            has_inline_val = True
        else:
            opt = arg
            has_inline_val = False
            if opt not in value_opts:
                if opt.startswith("-"):
                    raise UsageError(f"unknown option: {opt!r}")
                raise UsageError(f"unexpected positional argument: {opt!r}")
            if i + 1 >= n:
                raise UsageError(f"option {opt} requires a value")
            val = argv[i + 1]
            i += 1

        # Reject present-but-valueless options (empty value or swallowed flag).
        if val == "":
            raise UsageError(f"option {opt} requires a non-empty value")
        if not has_inline_val and val.startswith("-"):
            raise UsageError(
                f"option {opt} requires a value, got flag-like argument {val!r}"
            )

        if opt == "--all-checks-file":
            parsed["all_checks_file"] = val
        elif opt == "--scope":
            if val not in ("auto", "full"):
                raise UsageError(
                    f"invalid --scope value {val!r} (expected 'auto' or 'full')"
                )
            parsed["scope"] = val
        elif opt == "--only-checks":
            if not val.strip():
                raise UsageError("option --only-checks requires a non-empty value")
            parsed["only_checks"] = val
        elif opt == "--files-file":
            parsed["files_file"] = val
        elif opt == "--compare-json":
            parsed["compare_json"] = val
        elif opt == "--mode":
            if val not in ("id-check", "id-e2e-nightly"):
                raise UsageError(
                    f"invalid --mode value {val!r} (expected 'id-check' or 'id-e2e-nightly')"
                )
            parsed["mode"] = val

        i += 1

    if parsed["help"]:
        return parsed

    sources = [
        name
        for name, active in (
            ("--files-file", parsed["files_file"] is not None),
            ("--files-stdin", parsed["files_stdin"]),
            ("--compare-json", parsed["compare_json"] is not None),
        )
        if active
    ]
    if len(sources) > 1:
        raise UsageError(f"mutually exclusive input options: {', '.join(sources)}")

    return parsed


def default_all_checks_path() -> Path:
    return Path(__file__).resolve().parent / "id-pr-checks.txt"


def load_all_checks(path: Path) -> list[str]:
    try:
        raw = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        raise UsageError(f"cannot read --all-checks-file {str(path)!r}: {exc}") from exc
    checks: list[str] = []
    for line in raw.splitlines():
        stripped = line.split("#", 1)[0].strip()
        if stripped:
            checks.append(stripped)
    if not checks:
        raise UsageError(f"--all-checks-file {str(path)!r} contains no checks")
    return checks


def compute_canonical_matrix(all_checks: list[str]) -> list[str]:
    all_set = set(all_checks)
    missing_lint = sorted(LINT_AND_STATIC - all_set)
    missing_dups = sorted(DEDUP_DROPPED - all_set)
    if missing_lint or missing_dups:
        raise RuntimeError(
            f"guard drift: missing lint={missing_lint} dups={missing_dups}"
        )
    excluded = LINT_AND_STATIC | DEDUP_DROPPED
    remaining = [c for c in all_checks if c not in excluded]
    for req in REQUIRED_CANONICAL_MATRIX:
        if req not in remaining:
            raise RuntimeError(f"{req} missing from check-matrix")
    return remaining


def normalize_path(raw: str) -> str:
    p = raw.strip().replace("\\", "/")
    while p.startswith("./"):
        p = p[2:]
    return p


def load_changed_files_from_compare_json(
    path: Path,
) -> tuple[list[str] | None, str | None]:
    """Parse GitHub /compare JSON. Returns (paths, None) or (None, fail_closed_reason)."""
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        return None, f"compare JSON unreadable ({exc}); fail-closed to full"

    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        return None, f"invalid compare JSON ({exc}); fail-closed to full"

    if not isinstance(data, dict):
        return None, "compare JSON root is not an object; fail-closed to full"

    status = data.get("status")
    if not isinstance(status, str) or status not in SAFE_COMPARE_STATUSES:
        return (
            None,
            f"compare JSON status={status!r} is not incremental ({sorted(SAFE_COMPARE_STATUSES)}); fail-closed to full",
        )

    files = data.get("files")
    if not isinstance(files, list):
        return None, "compare JSON missing valid 'files' list; fail-closed to full"

    if len(files) >= COMPARE_API_TRUNCATION_LIMIT:
        return (
            None,
            f"compare JSON has {len(files)} files (>={COMPARE_API_TRUNCATION_LIMIT}, API truncation limit); fail-closed to full",
        )

    if status == "identical" and files:
        return None, "identical comparison includes file changes; fail-closed to full"

    paths: list[str] = []
    seen: set[str] = set()
    for idx, entry in enumerate(files):
        if not isinstance(entry, dict):
            return (
                None,
                f"compare JSON files[{idx}] is not an object; fail-closed to full",
            )
        filename = entry.get("filename")
        if not isinstance(filename, str) or not filename.strip():
            return (
                None,
                f"compare JSON files[{idx}].filename is missing or invalid; fail-closed to full",
            )
        norm = normalize_path(filename)
        if norm and norm not in seen:
            seen.add(norm)
            paths.append(norm)

        kind = entry.get("status")
        if kind is not None and kind not in (
            "added",
            "modified",
            "removed",
            "changed",
            "renamed",
            "copied",
            "unchanged",
        ):
            return (
                None,
                f"compare JSON files[{idx}] has unknown change type; fail-closed to full",
            )
        prev = entry.get("previous_filename")
        if kind in ("renamed", "copied") and prev is None:
            # The source could be the only ID path in the entire comparison.
            return (
                None,
                f"compare JSON files[{idx}] missing previous_filename; fail-closed to full",
            )
        if prev is not None:
            if not isinstance(prev, str) or not prev.strip():
                return (
                    None,
                    f"compare JSON files[{idx}].previous_filename is invalid; fail-closed to full",
                )
            norm_prev = normalize_path(prev)
            if norm_prev and norm_prev not in seen:
                seen.add(norm_prev)
                paths.append(norm_prev)

    return paths, None


def load_changed_files_from_lines(lines: list[str]) -> list[str]:
    paths: list[str] = []
    seen: set[str] = set()
    for line in lines:
        norm = normalize_path(line)
        if norm and norm not in seen:
            seen.add(norm)
            paths.append(norm)
    return paths


def is_id_doc_path(path: str) -> bool:
    if path in KITTY_FIXTURE_PATHS:
        return False
    if not path.startswith("pkgs/id/"):
        return False
    if path.endswith(".md"):
        return True
    return path.startswith(
        (
            "pkgs/id/book/",
            "pkgs/id/doc/",
            "pkgs/id/docs/",
            "pkgs/id/thoughts/",
        )
    )


def full_id_check_result(
    canonical_matrix: list[str], reason: str, changed_files_count: int | None
) -> dict[str, Any]:
    return {
        "mode": "full",
        "reason": reason,
        "changed_files_count": changed_files_count,
        "matrix_checks": list(canonical_matrix),
        "run_matrix": bool(canonical_matrix),
        "run_warmup": any(
            c not in {"roc-test", "test-rust-examples"} for c in canonical_matrix
        ),
        "run_no_world": True,
        "run_lint_and_static": True,
        "run_source_contracts": True,
        "run_world_snapshot_arm64": True,
        "run_native_formats": True,
        "run_firmware_host": True,
        "run_atlas_notes_hosts": True,
        "run_app_browsers": True,
    }


def classify_only_checks(
    raw_only: str, all_checks: list[str], canonical_matrix: list[str]
) -> dict[str, Any]:
    tokens = [tok.strip() for tok in raw_only.replace(",", " ").split() if tok.strip()]
    if not tokens:
        raise UsageError("--only-checks contained no check names")

    all_set = set(all_checks)
    unknown = [tok for tok in tokens if tok not in all_set]
    if unknown:
        raise UsageError(
            f"unknown check name(s) in --only-checks: {', '.join(unknown)}"
        )

    selected_matrix_set: set[str] = set()
    run_lint = False
    for tok in tokens:
        if tok in LINT_AND_STATIC:
            run_lint = True
        else:
            canonical = CHECK_ALIASES.get(tok, tok)
            selected_matrix_set.add(canonical)

    matrix_checks = [c for c in canonical_matrix if c in selected_matrix_set]
    return {
        "mode": "only-checks",
        "reason": f"explicit --only-checks: {','.join(tokens)}",
        "changed_files_count": None,
        "matrix_checks": matrix_checks,
        "run_matrix": bool(matrix_checks),
        "run_warmup": any(
            c not in {"roc-test", "test-rust-examples"} for c in matrix_checks
        ),
        "run_no_world": False,
        "run_lint_and_static": run_lint,
        "run_source_contracts": False,
        "run_world_snapshot_arm64": False,
        "run_native_formats": False,
        "run_firmware_host": False,
        "run_atlas_notes_hosts": False,
        "run_app_browsers": False,
    }


def classify_id_check(paths: list[str], canonical_matrix: list[str]) -> dict[str, Any]:
    canonical_set = set(canonical_matrix)

    # First check for any global trigger.
    for path in paths:
        if path in GLOBAL_EXACT_FILES or path.startswith(GLOBAL_PREFIXES):
            return full_id_check_result(
                canonical_matrix,
                f"global trigger changed: {path}",
                len(paths),
            )

    selected_matrix: set[str] = set()
    run_no_world = False
    run_lint_and_static = False
    run_source_contracts = False
    run_world_snapshot_arm64 = False
    run_native_formats = False
    run_firmware_host = False
    run_atlas_notes_hosts = False
    run_app_browsers = False

    categories: set[str] = set()

    for path in paths:
        # 1. Kitty fixture (referenced by test-web-unit and roc-test).
        if path in KITTY_FIXTURE_PATHS:
            categories.add("kitty-fixture")
            run_lint_and_static = True
            selected_matrix.add("roc-test")
            continue

        # The source-contracts job imports these adapters directly. Treat
        # the canonical system definitions and bundled notices as inputs
        # even when no files in pkgs/id changed.
        if is_cartridge_sibling(path):
            categories.add("cartridge-contracts")
            # Test modules are outside the packaged closure.
            # Genesis ships a .md ROM, so do not filter by suffix here.
            if not path.startswith("pkgs/id-explorer/platforms/test/"):
                selected_matrix.update(("test-native-shell", "test-tui-shell"))
            run_source_contracts = True
            run_lint_and_static = True
            continue

        # 2. Sibling id-explorer modules imported by test-web-unit.
        if path.startswith(ID_EXPLORER_WEB_PREFIXES):
            categories.add("id-explorer-web")
            if path.startswith("pkgs/id-explorer/src/"):
                run_source_contracts = True
            run_lint_and_static = True
            continue

        # 2b. Sibling atlas-search crate built by atlas-notes-hosts (verify_hosts.sh).
        if path.startswith("pkgs/atlas-search/"):
            categories.add("atlas-search")
            run_atlas_notes_hosts = True
            continue

        # 3. Files completely outside pkgs/id/ are unrelated.
        if not path.startswith("pkgs/id/"):
            continue

        # 4. Docs-only under pkgs/id/.
        if is_id_doc_path(path):
            categories.add("docs")
            run_lint_and_static = True
            continue

        # 5. Web / E2E assets & configs.
        if path.startswith("pkgs/id/web/"):
            categories.add("web")
            run_lint_and_static = True
            run_source_contracts = True
            selected_matrix.update(("build", "release"))
            continue

        if path.startswith("pkgs/id/e2e/"):
            categories.add("e2e")
            run_lint_and_static = True
            run_app_browsers = True
            run_atlas_notes_hosts = True
            continue

        if path in ("pkgs/id/biome.json", "pkgs/id/.prettierignore"):
            categories.add("web-config")
            run_lint_and_static = True
            continue

        # 6. Roc packages, platforms, apps, and .roc examples.
        if path.startswith("pkgs/id/packages/"):
            categories.add("roc-packages")
            run_lint_and_static = True
            run_source_contracts = True
            run_app_browsers = True
            run_atlas_notes_hosts = True
            selected_matrix.update(("roc-test", "roc-examples"))
            continue

        if path.startswith("pkgs/id/platforms/"):
            categories.add("roc-platforms")
            run_lint_and_static = True
            run_source_contracts = True
            run_app_browsers = True
            run_atlas_notes_hosts = True
            selected_matrix.update(("roc-test", "roc-examples"))
            continue

        if path.startswith("pkgs/id/apps/"):
            categories.add("roc-apps")
            run_lint_and_static = True
            run_source_contracts = True
            selected_matrix.add("roc-test")
            if path.startswith(ROC_EXAMPLE_APPS):
                selected_matrix.add("roc-examples")
            if path.startswith("pkgs/id/apps/atlas-notes/"):
                run_atlas_notes_hosts = True
            if path.startswith(
                ("pkgs/id/apps/meeting-planner/", "pkgs/id/apps/study/")
            ):
                run_app_browsers = True
            continue

        if path.startswith("pkgs/id/examples/") and path.endswith(".roc"):
            categories.add("roc-examples")
            run_lint_and_static = True
            selected_matrix.update(("roc-test", "roc-examples"))
            continue

        # 7. Isolated Rust examples & firmware.
        if path.startswith("pkgs/id/examples/rust-counter/"):
            categories.add("rust-counter")
            run_lint_and_static = True
            selected_matrix.update(("rust-counter-wasm", "test-rust-examples"))
            continue

        if path.startswith("pkgs/id/examples/flock-"):
            categories.add("rust-examples")
            run_lint_and_static = True
            selected_matrix.add("test-rust-examples")
            continue

        if path.startswith("pkgs/id/firmware/"):
            categories.add("firmware")
            run_lint_and_static = True
            run_firmware_host = True
            continue

        # 8. Workspace crates (isolated leaf crates vs core crates).
        if path.startswith("pkgs/id/crates/"):
            rel = path[len("pkgs/id/crates/") :]
            parts = rel.split("/", 1)
            crate_dir = parts[0]
            subpath = parts[1] if len(parts) > 1 else ""

            # pkgs/id/build.rs reads every crates/*/Cargo.toml for version stamping
            # and warmup-cargo-deps hashes them; treat Cargo.toml edits as full.
            if subpath == "Cargo.toml":
                return full_id_check_result(
                    canonical_matrix,
                    f"workspace crate manifest changed: {path}",
                    len(paths),
                )

            if crate_dir in LEAF_CRATES:
                categories.add(f"leaf:{crate_dir}")
                run_lint_and_static = True
                selected_matrix.update(LEAF_CRATES[crate_dir])
                continue

            if crate_dir not in KNOWN_CORE_CRATES:
                return full_id_check_result(
                    canonical_matrix,
                    f"unrecognized workspace crate: {crate_dir} (fail-closed)",
                    len(paths),
                )

            # Core / shared workspace crate.
            categories.add(f"crate:{crate_dir}")
            run_lint_and_static = True
            run_no_world = True
            run_world_snapshot_arm64 = True
            selected_matrix.update(CORE_RUST_MATRIX_CHECKS)
            if crate_dir in DOWNSTREAM_SHELL_TRIGGERS:
                selected_matrix.update(
                    (
                        "test-native-shell",
                        "test-tui-shell",
                        "test-hw-shell",
                        "test-android-remote",
                    )
                )
            if crate_dir in BEVY_PRESENTER_DEP_TRIGGERS:
                selected_matrix.add("test-bevy-presenter")
            if crate_dir in NATIVE_FORMATS_DEP_TRIGGERS:
                run_native_formats = True
            if crate_dir in FIRMWARE_DEP_TRIGGERS:
                run_firmware_host = True
            if crate_dir in ATLAS_NOTES_DEP_TRIGGERS:
                run_atlas_notes_hosts = True
            continue

        # 9. Core root Rust sources, tests, contracts, fixtures.
        if path.startswith(CORE_RUST_DIRS):
            categories.add("core-rust")
            run_lint_and_static = True
            run_no_world = True
            run_world_snapshot_arm64 = True
            selected_matrix.update(CORE_RUST_MATRIX_CHECKS)
            if path.startswith("pkgs/id/src/"):
                selected_matrix.update(
                    (
                        "test-native-shell",
                        "test-tui-shell",
                        "test-hw-shell",
                        "test-android-remote",
                    )
                )
                run_firmware_host = True
                run_native_formats = True
            if path.startswith("pkgs/id/contract/"):
                selected_matrix.update(
                    (
                        "test-native-shell",
                        "test-tui-shell",
                        "test-hw-shell",
                    )
                )
            continue

        # 10. Fail-closed on ANY unrecognized path under pkgs/id/.
        return full_id_check_result(
            canonical_matrix,
            f"unrecognized pkgs/id path: {path} (fail-closed)",
            len(paths),
        )

    matrix_checks = [
        c for c in canonical_matrix if c in selected_matrix and c in canonical_set
    ]
    if not categories:
        reason = "no pkgs/id or related paths changed"
    else:
        reason = f"filtered categories: {', '.join(sorted(categories))}"

    return {
        "mode": "filtered",
        "reason": reason,
        "changed_files_count": len(paths),
        "matrix_checks": matrix_checks,
        "run_matrix": bool(matrix_checks),
        "run_warmup": any(
            c not in {"roc-test", "test-rust-examples"} for c in matrix_checks
        ),
        "run_no_world": run_no_world,
        "run_lint_and_static": run_lint_and_static,
        "run_source_contracts": run_source_contracts,
        "run_world_snapshot_arm64": run_world_snapshot_arm64,
        "run_native_formats": run_native_formats,
        "run_firmware_host": run_firmware_host,
        "run_atlas_notes_hosts": run_atlas_notes_hosts,
        "run_app_browsers": run_app_browsers,
    }


def classify_id_e2e_nightly(paths: list[str]) -> dict[str, Any]:
    e2e_workflow_files = {
        ".github/workflows/id-e2e-nightly.yml",
        ".github/scripts/id-changed-checks.py",
    }
    for path in paths:
        if path in e2e_workflow_files or path in KITTY_FIXTURE_PATHS:
            return {
                "mode": "filtered",
                "reason": f"relevant E2E trigger changed: {path}",
                "changed_files_count": len(paths),
                "run_e2e": True,
            }
        if path.startswith("pkgs/id-explorer/") and (
            not path.endswith(".md")
            or path.startswith(
                (
                    "pkgs/id-explorer/platforms/notices/",
                    "pkgs/id-explorer/platforms/fixtures/",
                )
            )
        ):
            return {
                "mode": "filtered",
                "reason": f"relevant pkgs/id-explorer code changed: {path}",
                "changed_files_count": len(paths),
                "run_e2e": True,
            }
        if path.startswith("pkgs/id/") and not is_id_doc_path(path):
            return {
                "mode": "filtered",
                "reason": f"relevant pkgs/id code changed: {path}",
                "changed_files_count": len(paths),
                "run_e2e": True,
            }

    return {
        "mode": "filtered",
        "reason": "no non-doc pkgs/id or pkgs/id-explorer changes since baseline",
        "changed_files_count": len(paths),
        "run_e2e": False,
    }


def main(argv: list[str]) -> int:
    try:
        opts = parse_args(argv)
    except UsageError as exc:
        print(f"id-changed-checks: usage error: {exc}", file=sys.stderr)
        print(usage_text(), file=sys.stderr)
        return 2

    if opts["help"]:
        print(__doc__.strip())
        return 0

    mode: str = opts["mode"]
    scope: str = opts["scope"]
    only_checks_raw: str = opts["only_checks"]

    all_checks: list[str] = []
    canonical_matrix: list[str] = []
    if mode == "id-check":
        checks_path = (
            Path(opts["all_checks_file"])
            if opts["all_checks_file"] is not None
            else default_all_checks_path()
        )
        try:
            all_checks = load_all_checks(checks_path)
            canonical_matrix = compute_canonical_matrix(all_checks)
        except UsageError as exc:
            print(f"id-changed-checks: usage error: {exc}", file=sys.stderr)
            return 2

    result: dict[str, Any]
    if mode == "id-e2e-nightly":
        if only_checks_raw.strip():
            result = {
                "mode": "only-checks",
                "reason": f"explicit --only-checks: {only_checks_raw.strip()}",
                "changed_files_count": None,
                "run_e2e": True,
            }
        elif scope == "full":
            result = {
                "mode": "full",
                "reason": "scope=full",
                "changed_files_count": None,
                "run_e2e": True,
            }
        else:
            paths: list[str] | None = None
            fail_reason: str | None = None
            if opts["compare_json"] is not None:
                paths, fail_reason = load_changed_files_from_compare_json(
                    Path(opts["compare_json"])
                )
            elif opts["files_file"] is not None:
                try:
                    lines = (
                        Path(opts["files_file"])
                        .read_text(encoding="utf-8")
                        .splitlines()
                    )
                except (OSError, UnicodeDecodeError) as exc:
                    fail_reason = f"files-file unreadable ({exc}); fail-closed to full"
                else:
                    paths = load_changed_files_from_lines(lines)
            elif opts["files_stdin"]:
                paths = load_changed_files_from_lines(sys.stdin.read().splitlines())
            else:
                fail_reason = "no changed-files input provided; fail-closed to full"

            if fail_reason is not None or paths is None:
                result = {
                    "mode": "full",
                    "reason": fail_reason or "fail-closed to full",
                    "changed_files_count": None,
                    "run_e2e": True,
                }
            else:
                result = classify_id_e2e_nightly(paths)
    else:
        if only_checks_raw.strip():
            try:
                result = classify_only_checks(
                    only_checks_raw, all_checks, canonical_matrix
                )
            except UsageError as exc:
                print(f"id-changed-checks: usage error: {exc}", file=sys.stderr)
                return 2
        elif scope == "full":
            result = full_id_check_result(canonical_matrix, "scope=full", None)
        else:
            paths = None
            fail_reason = None
            if opts["compare_json"] is not None:
                paths, fail_reason = load_changed_files_from_compare_json(
                    Path(opts["compare_json"])
                )
            elif opts["files_file"] is not None:
                try:
                    lines = (
                        Path(opts["files_file"])
                        .read_text(encoding="utf-8")
                        .splitlines()
                    )
                except (OSError, UnicodeDecodeError) as exc:
                    fail_reason = f"files-file unreadable ({exc}); fail-closed to full"
                else:
                    paths = load_changed_files_from_lines(lines)
            elif opts["files_stdin"]:
                paths = load_changed_files_from_lines(sys.stdin.read().splitlines())
            else:
                fail_reason = "no changed-files input provided; fail-closed to full"

            if fail_reason is not None or paths is None:
                result = full_id_check_result(
                    canonical_matrix,
                    fail_reason or "fail-closed to full",
                    None,
                )
            else:
                result = classify_id_check(paths, canonical_matrix)

    if opts["compact_json"]:
        print(json.dumps(result, separators=(",", ":")))
    else:
        print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
