#!/usr/bin/env python3
"""Unit tests for .github/scripts/actions-lock.py.

Every test method documents its oracle in its docstring per AGENTS.md.
Run with:
  python3 -m unittest discover -s .github/scripts -p 'test_actions_lock.py' -v
"""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import re
import sys
import tempfile
import unittest

SCRIPT_PATH = Path(__file__).resolve().parent / "actions-lock.py"
SPEC = importlib.util.spec_from_file_location("actions_lock", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
actions_lock = importlib.util.module_from_spec(SPEC)
sys.modules["actions_lock"] = actions_lock
SPEC.loader.exec_module(actions_lock)

SHA_A = "3d3c42e5aac5ba805825da76410c181273ba90b1"
SHA_B = "d8cbb8045d7f43706b9177cceb36c1f91a6644d5"
SHA_C = "f87e5991a6d7451dcb8d9637bfbc97413f497069"
SHA_D = "c3c9e263c25d99ce0380d002d59b67737d91b0dc"
SHA_TAG_OBJ = "1111111111111111111111111111111111111111"


def _write_repo_file(root: Path, rel: str, content: str) -> Path:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def _make_lock(
    actions: dict[str, dict[str, object]],
    pending_pins: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    data: dict[str, object] = {
        "schema_version": 1,
        "updated_at": "2026-12-31T00:00:00Z",
        "excluded_actions": ["dtolnay/rust-toolchain"],
        "excluded_prefixes": ["./", "developing-today/", "dezren39/", "docker://"],
    }
    if pending_pins:
        data["pending_pins"] = pending_pins
    data["actions"] = actions
    return data


class TestParseArgsContract(unittest.TestCase):
    def test_requires_exactly_one_mode(self) -> None:
        """Oracle: #3352 arg contract — missing or conflicting mode exits 2."""
        with self.assertRaises(SystemExit) as ctx:
            actions_lock.parse_args([])
        self.assertEqual(ctx.exception.code, 2)

        with self.assertRaises(SystemExit) as ctx:
            actions_lock.parse_args(["--check", "--write"])
        self.assertEqual(ctx.exception.code, 2)

    def test_rejects_unknown_flag_and_stray_positional(self) -> None:
        """Oracle: #3352 arg contract — unknown flags and stray positionals exit 2."""
        for bad_argv in (
            ["--check", "--bogus"],
            ["--check", "extra-positional"],
            ["--chck"],  # no abbreviations / typo
            ["--check", "--allow-file"],  # missing value
        ):
            with self.subTest(argv=bad_argv):
                with self.assertRaises(SystemExit) as ctx:
                    actions_lock.parse_args(bad_argv)
                self.assertEqual(ctx.exception.code, 2)

    def test_rejects_incompatible_flag_combinations(self) -> None:
        """Oracle: #3352 arg contract — mode-specific flags refused in wrong mode."""
        for bad_argv in (
            ["--check", "--dry-run"],
            ["--write", "--allow-file", ".github/workflows/a.yml"],
            ["--check", "--only", "actions/checkout"],
            ["--update", "--only", "not-a-repo"],
            ["--check", "--root", "/nonexistent/path/that/should/not/exist"],
        ):
            with self.subTest(argv=bad_argv):
                with self.assertRaises(SystemExit) as ctx:
                    actions_lock.parse_args(bad_argv)
                self.assertEqual(ctx.exception.code, 2)


class TestCheckLock(unittest.TestCase):
    def test_check_passes_with_pinned_uses_and_exclusions(self) -> None:
        """Oracle: spec — SHA-pinned third-party actions pass; local/internal/toolchain excluded."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root,
                ".github/workflows/ci.yml",
                f"""jobs:
  build:
    steps:
      # uses: fake/commented@v1
      - uses: actions/checkout@{SHA_A} # v7.0.1
      - uses: ./local-action
      - uses: developing-today/code/.github/workflows/shared.yml@main
      - uses: dezren39/fleet/.github/workflows/archive.yml@main
      - uses: dtolnay/rust-toolchain@1.99.1
      - uses: docker://alpine:3.20
""",
            )
            _write_repo_file(
                root,
                ".github/actions/my-action/action.yml",
                f"""name: test
description: test
runs:
  using: composite
  steps:
    - uses: "actions/setup-go@{SHA_B}" # v7.1.0
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock(
                        {
                            "actions/checkout": {
                                "sha": SHA_A,
                                "tag": "v7.0.1",
                                "uses_count": 1,
                            },
                            "actions/setup-go": {
                                "sha": SHA_B,
                                "tag": "v7.1.0",
                                "uses_count": 1,
                            },
                        }
                    )
                ),
            )
            res = actions_lock.check_lock(root, lock_path)
            self.assertTrue(res.ok, msg=res.errors)
            self.assertEqual(res.files_scanned, 2)
            self.assertEqual(res.pinned_uses, 2)
            self.assertEqual(res.errors, [])

    def test_check_fails_on_unpinned_mismatch_and_missing_entry(self) -> None:
        """Oracle: spec — floating tag, SHA mismatch, and missing lock entry each fail check."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root,
                ".github/workflows/bad.yml",
                f"""steps:
  - uses: actions/checkout@v7
  - uses: actions/setup-go@{SHA_A}
  - uses: owner/untracked@{SHA_C}
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock(
                        {
                            "actions/checkout": {"sha": SHA_A, "tag": "v7.0.1"},
                            "actions/setup-go": {"sha": SHA_B, "tag": "v7.1.0"},
                        }
                    )
                ),
            )
            res = actions_lock.check_lock(root, lock_path)
            self.assertFalse(res.ok)
            joined = "\n".join(res.errors)
            self.assertIn("unpinned action", joined)
            self.assertIn("sha mismatch", joined)
            self.assertIn("missing lock entry", joined)

    def test_check_honors_pending_pins_and_notes_resolved_entries(self) -> None:
        """Oracle: spec — pending_pins allow listed floating ref with warning and note once pinned."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root,
                ".github/workflows/deploy.yml",
                f"""steps:
  - uses: docker/setup-buildx-action@v4
  - uses: docker/build-push-action@{SHA_D} # v7.4.0
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock(
                        {
                            "docker/setup-buildx-action": {
                                "sha": SHA_C,
                                "tag": "v4.4.1",
                            },
                            "docker/build-push-action": {"sha": SHA_D, "tag": "v7.4.0"},
                        },
                        pending_pins=[
                            {
                                "file": ".github/workflows/deploy.yml",
                                "actions": [
                                    "docker/setup-buildx-action",
                                    "docker/build-push-action",
                                ],
                                "reason": "pending M2 merge",
                            }
                        ],
                    )
                ),
            )
            res = actions_lock.check_lock(root, lock_path)
            self.assertTrue(res.ok, msg=res.errors)
            self.assertEqual(res.pending_uses, 1)
            self.assertEqual(res.pinned_uses, 1)
            self.assertTrue(any("setup-buildx-action" in w for w in res.warnings))
            self.assertTrue(any("build-push-action" in n for n in res.notes))

    def test_check_honors_allow_file(self) -> None:
        """Oracle: CLI contract — --allow-file permits floating refs only in the named file."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root, ".github/workflows/a.yml", "- uses: actions/checkout@v7\n"
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock({"actions/checkout": {"sha": SHA_A, "tag": "v7.0.1"}})
                ),
            )
            res_fail = actions_lock.check_lock(root, lock_path)
            self.assertFalse(res_fail.ok)

            for raw_allow in (".github/workflows/a.yml", "./.github/workflows/a.yml"):
                parsed = actions_lock.parse_args(
                    ["--check", "--root", str(root), "--allow-file", raw_allow]
                )
                self.assertEqual(parsed.allow_file, [".github/workflows/a.yml"])
                res_ok = actions_lock.check_lock(
                    root, lock_path, allow_files=parsed.allow_file
                )
                self.assertTrue(
                    res_ok.ok, msg=f"failed for {raw_allow!r}: {res_ok.errors}"
                )
                self.assertEqual(res_ok.allowed_floating_uses, 1)


class TestWriteAndUpdateLock(unittest.TestCase):
    def test_write_preserves_metadata_prunes_pending_and_respects_dry_run(self) -> None:
        """Oracle: spec — --write preserves unchanged tag/resolved_at, prunes resolved pending_pins, honors --dry-run."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root,
                ".github/workflows/ci.yml",
                f"""steps:
  - uses: actions/checkout@{SHA_A} # v7
  - uses: docker/setup-buildx-action@{SHA_C} # v4.4.1
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock(
                        {
                            "actions/checkout": {
                                "sha": SHA_A,
                                "tag": "v7.0.1",
                                "resolved_at": "2026-12-01T00:00:00Z",
                            },
                            "docker/setup-buildx-action": {
                                "sha": SHA_C,
                                "tag": "v4.4.1",
                                "resolved_at": "2026-12-01T00:00:00Z",
                            },
                        },
                        pending_pins=[
                            {
                                "file": ".github/workflows/ci.yml",
                                "actions": ["docker/setup-buildx-action"],
                                "reason": "now resolved",
                            }
                        ],
                    )
                ),
            )
            before = lock_path.read_text(encoding="utf-8")

            ok, dry_data, errs = actions_lock.write_lock(root, lock_path, dry_run=True)
            self.assertTrue(ok, msg=errs)
            self.assertEqual(lock_path.read_text(encoding="utf-8"), before)
            self.assertNotIn("pending_pins", dry_data)

            ok, data, errs = actions_lock.write_lock(root, lock_path, dry_run=False)
            self.assertTrue(ok, msg=errs)
            self.assertEqual(data["actions"]["actions/checkout"]["tag"], "v7.0.1")
            self.assertEqual(
                data["actions"]["actions/checkout"]["resolved_at"],
                "2026-12-01T00:00:00Z",
            )
            self.assertNotIn(
                "pending_pins", json.loads(lock_path.read_text(encoding="utf-8"))
            )

    def test_resolve_latest_release_dereferences_annotated_tag_and_falls_back(
        self,
    ) -> None:
        """Oracle: GitHub git-refs API semantics — annotated tags dereference to commit SHA; missing release falls back to /tags."""

        def fake_annotated(endpoint: str) -> object:
            if endpoint == "repos/foo/bar/releases/latest":
                return {"tag_name": "v2.0.0"}
            if endpoint == "repos/foo/bar/git/ref/tags/v2.0.0":
                return {"object": {"type": "tag", "sha": SHA_TAG_OBJ}}
            if endpoint == f"repos/foo/bar/git/tags/{SHA_TAG_OBJ}":
                return {"object": {"type": "commit", "sha": SHA_B}}
            raise AssertionError(f"unexpected endpoint {endpoint}")

        self.assertEqual(
            actions_lock.resolve_latest_release("foo/bar", api_get=fake_annotated),
            ("v2.0.0", SHA_B),
        )

        def fake_tags_fallback(endpoint: str) -> object:
            if endpoint == "repos/foo/baz/releases/latest":
                raise RuntimeError("404")
            if endpoint == "repos/foo/baz/tags?per_page=1":
                return [{"name": "v1.2.3"}]
            if endpoint == "repos/foo/baz/git/ref/tags/v1.2.3":
                return {"object": {"type": "commit", "sha": SHA_A}}
            raise AssertionError(f"unexpected endpoint {endpoint}")

        self.assertEqual(
            actions_lock.resolve_latest_release("foo/baz", api_get=fake_tags_fallback),
            ("v1.2.3", SHA_A),
        )

    def test_update_lock_rewrites_workflows_and_honors_dry_run_and_only(self) -> None:
        """Oracle: spec — --update rewrites SHA and tag comment (preserving subpath/quotes) and honors --dry-run."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            wf = _write_repo_file(
                root,
                ".github/workflows/ci.yml",
                f"""steps:
  - uses: actions/checkout@{SHA_A} # v7.0.1
  - uses: "actions/setup-go/sub@{SHA_B}" # v7
  - uses: dtolnay/rust-toolchain@1.99.1
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                json.dumps(
                    _make_lock(
                        {
                            "actions/checkout": {
                                "sha": SHA_A,
                                "tag": "v7.0.1",
                                "uses_count": 1,
                            },
                            "actions/setup-go": {
                                "sha": SHA_B,
                                "tag": "v7.1.0",
                                "uses_count": 1,
                            },
                        }
                    )
                ),
            )

            def fake_api(endpoint: str) -> object:
                if endpoint == "repos/actions/setup-go/releases/latest":
                    return {"tag_name": "v7.2.0"}
                if endpoint == "repos/actions/setup-go/git/ref/tags/v7.2.0":
                    return {"object": {"type": "commit", "sha": SHA_C}}
                raise AssertionError(f"unexpected endpoint {endpoint}")

            orig_wf = wf.read_text(encoding="utf-8")
            dry = actions_lock.update_lock(
                root,
                lock_path,
                only=["actions/setup-go"],
                dry_run=True,
                api_get=fake_api,
            )
            self.assertTrue(dry["changed"])
            self.assertEqual(dry["files_changed"], 1)
            self.assertEqual(wf.read_text(encoding="utf-8"), orig_wf)

            live = actions_lock.update_lock(
                root,
                lock_path,
                only=["actions/setup-go"],
                dry_run=False,
                api_get=fake_api,
            )
            self.assertTrue(live["changed"])
            updated_wf = wf.read_text(encoding="utf-8")
            self.assertIn(f'uses: "actions/setup-go/sub@{SHA_C}" # v7.2.0', updated_wf)
            self.assertIn(f"uses: actions/checkout@{SHA_A} # v7.0.1", updated_wf)
            self.assertIn("uses: dtolnay/rust-toolchain@1.99.1", updated_wf)

            lock_out = json.loads(lock_path.read_text(encoding="utf-8"))
            self.assertEqual(lock_out["actions"]["actions/setup-go"]["sha"], SHA_C)
            self.assertEqual(lock_out["actions"]["actions/setup-go"]["tag"], "v7.2.0")

            with self.assertRaises(ValueError):
                actions_lock.update_lock(
                    root,
                    lock_path,
                    only=["unknown/action"],
                    dry_run=True,
                    api_get=fake_api,
                )

    def test_update_lock_writes_metadata_changes_without_release_bump(self) -> None:
        """Oracle: spec — --update writes pruned pending_pins and refreshed uses_count even when changes is empty (unless --dry-run)."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write_repo_file(
                root,
                ".github/workflows/ci.yml",
                f"""steps:
  - uses: actions/checkout@{SHA_A} # v7.0.1
  - uses: actions/checkout@{SHA_A} # v7.0.1
""",
            )
            lock_path = _write_repo_file(
                root,
                ".github/actions-lock.json",
                actions_lock.format_lock_json(
                    _make_lock(
                        {
                            "actions/checkout": {
                                "sha": SHA_A,
                                "tag": "v7.0.1",
                                "resolved_at": "2026-12-01T00:00:00Z",
                                "uses_count": 1,
                            }
                        },
                        pending_pins=[
                            {
                                "file": ".github/workflows/ci.yml",
                                "actions": ["actions/checkout"],
                                "reason": "now pinned",
                            }
                        ],
                    )
                ),
            )
            orig_lock = lock_path.read_text(encoding="utf-8")

            def fake_unchanged(endpoint: str) -> object:
                if endpoint == "repos/actions/checkout/releases/latest":
                    return {"tag_name": "v7.0.1"}
                if endpoint == "repos/actions/checkout/git/ref/tags/v7.0.1":
                    return {"object": {"type": "commit", "sha": SHA_A}}
                raise AssertionError(f"unexpected endpoint {endpoint}")

            dry = actions_lock.update_lock(
                root,
                lock_path,
                dry_run=True,
                api_get=fake_unchanged,
            )
            self.assertFalse(dry["changed"])
            self.assertEqual(lock_path.read_text(encoding="utf-8"), orig_lock)

            live = actions_lock.update_lock(
                root,
                lock_path,
                dry_run=False,
                api_get=fake_unchanged,
            )
            self.assertTrue(live["changed"])
            self.assertEqual(live["updated_actions"], [])
            lock_out = json.loads(lock_path.read_text(encoding="utf-8"))
            self.assertEqual(lock_out["actions"]["actions/checkout"]["uses_count"], 2)
            self.assertNotIn("pending_pins", lock_out)


class TestActionsLockUpdateWorkflowContract(unittest.TestCase):
    """Keep these tests usable before the optional PyYAML installation."""

    workflows = actions_lock.default_root() / ".github" / "workflows"
    updater = (workflows / "actions-lock-update.yml").read_text(encoding="utf-8")

    def test_pins_match_workflow_lint(self) -> None:
        """Oracle: both validators download the same release and verify the same digest."""
        lint = (self.workflows / "workflow-lint.yml").read_text(encoding="utf-8")
        for name, pattern in (
            ("VERSION", r"\d+\.\d+\.\d+"),
            ("SHA256", "[0-9a-f]{64}"),
        ):
            binding = re.compile(rf'^  ACTIONLINT_{name}: "({pattern})"$', re.MULTILINE)
            expected = binding.findall(lint)
            self.assertEqual(len(expected), 1, name)
            self.assertEqual(binding.findall(self.updater), expected, name)

    def test_changed_updates_bootstrap_both_tools_before_validation(self) -> None:
        """Oracle: changed updates verify before extraction, then validate with both tools."""
        steps = self.updater.split("\n      - ")[1:]

        def changed_step(marker: str) -> int:
            found = [i for i, step in enumerate(steps) if marker in step]
            self.assertEqual(len(found), 1, marker)
            self.assertIn(
                "        if: steps.update.outputs.changed == 'true'",
                steps[found[0]].splitlines(),
            )
            return found[0]

        install = changed_step("ACTIONLINT_BIN=")
        ensure_yaml = changed_step("import yaml")
        validate = changed_step("run: bash .github/scripts/check-workflows.sh")
        self.assertLess(install, validate)
        self.assertLess(ensure_yaml, validate)
        self.assertIn("'pyyaml>=6,<7'", steps[ensure_yaml])
        script = steps[install]
        commands = [
            "set -euo pipefail",
            'tarball="actionlint_${ACTIONLINT_VERSION}_linux_amd64.tar.gz"',
            'curl -fsSL -o "$RUNNER_TEMP/$tarball"',
            "https://github.com/rhysd/actionlint/releases/download/v${ACTIONLINT_VERSION}/$tarball",
            'echo "$ACTIONLINT_SHA256  $RUNNER_TEMP/$tarball" | sha256sum -c -',
            'tar -xzf "$RUNNER_TEMP/$tarball" -C "$RUNNER_TEMP" actionlint',
            'echo "ACTIONLINT_BIN=$RUNNER_TEMP/actionlint" >> "$GITHUB_ENV"',
        ]
        positions = [script.index(command) for command in commands]
        self.assertEqual(positions, sorted(positions))


if __name__ == "__main__":
    unittest.main()
