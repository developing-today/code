#!/usr/bin/env python3
"""Keep Dependabot npm targets manifest-backed and exclude tarball builds."""

import json
import re
import subprocess
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CONFIG = ROOT / ".github" / "dependabot.yml"
TARBALL_DIRS = {
    "pkgs/cf",
    "pkgs/grok-cli",
    "pkgs/supergateway",
    "pkgs/wrangler",
    "pkgs/command-code",
    "pkgs/desktop-commander",
}
BUN_DIRS = {
    "pkgs/fleet/conductor-hosted",
    "pkgs/fleet/drive-door",
    "pkgs/id/e2e",
    "pkgs/id/web",
    "pkgs/mcpx/plugin/opencode",
    "pkgs/pm-search/worker",
    "pm-stack/aggregator",
    "pm-stack/dispatch",
    "pm-stack/dispatch-hosted",
    "pm-stack/pm-service",
    "pm-stack/projector",
    "pm-stack/voice-line-worker",
    "pm-stack/voice-line-worker/ci",
}
BUN_TARGETS = BUN_DIRS


def npm_blocks(text):
    return re.findall(
        r'(?ms)^  - package-ecosystem: "npm"\n(.*?)(?=^  - package-ecosystem:|\Z)',
        text,
    )


def npm_block(text):
    # The shared enumerated block is the one carrying a `directories:`
    # list. Single-directory npm blocks are deliberate splits (the
    # grok-cli ignore carrier, #15492; the atlas-search/worker vitest
    # split, #16880) and are covered by npm_single_directories below.
    enumerated = [
        block
        for block in npm_blocks(text)
        if re.search(r"(?m)^    directories:", block)
    ]
    if len(enumerated) != 1:
        raise AssertionError(
            f"expected one enumerated npm update block, found {len(enumerated)}"
        )
    return enumerated[0]


def npm_single_directories(text):
    singles = []
    for block in npm_blocks(text):
        if re.search(r"(?m)^    directories:", block):
            continue
        match = re.search(r'(?m)^    directory: "([^"]+)"', block)
        if not match:
            raise AssertionError("npm block has neither directories nor directory")
        singles.append(match.group(1))
    return singles


def bun_blocks(text):
    return re.findall(
        r'(?ms)^  - package-ecosystem: "bun"\n(.*?)(?=^  - package-ecosystem:|\Z)',
        text,
    )


def bun_block(text):
    # The shared enumerated block is the one carrying a `directories:`
    # list. Single-directory Bun blocks can carry directory-specific
    # ignores (the id e2e Playwright pin) and are covered separately.
    enumerated = [
        block
        for block in bun_blocks(text)
        if re.search(r"(?m)^    directories:", block)
    ]
    if len(enumerated) != 1:
        raise AssertionError(
            f"expected one enumerated Bun update block, found {len(enumerated)}"
        )
    return enumerated[0]


def bun_single_directories(text):
    singles = []
    for block in bun_blocks(text):
        if re.search(r"(?m)^    directories:", block):
            continue
        match = re.search(r'(?m)^    directory: "([^"]+)"', block)
        if not match:
            raise AssertionError("Bun block has neither directories nor directory")
        singles.append(match.group(1))
    return singles


def list_values(block, key):
    match = re.search(rf"(?m)^    {re.escape(key)}:\n((?:      - .*\n)+)", block)
    if not match:
        raise AssertionError(f"missing {key} list in npm block")
    return [line.strip()[2:].strip().strip('"') for line in match.group(1).splitlines()]


class DependabotNpmTargetTests(unittest.TestCase):
    def test_every_npm_target_has_a_manifest_and_tarball_dirs_are_not_targets(self):
        block = npm_block(CONFIG.read_text())
        targets = {
            path.lstrip("/") or "." for path in list_values(block, "directories")
        }
        exclusions = set(list_values(block, "exclude-paths"))

        tracked_manifests = subprocess.check_output(
            ["git", "-C", str(ROOT), "ls-files", "**/package.json", "package.json"],
            text=True,
        ).splitlines()
        manifest_dirs = {
            str(Path(path).parent) if Path(path).parent != Path(".") else "."
            for path in tracked_manifests
        }
        # The repository root is intentionally not an npm target: root
        # discovery was the path that let lock-only subdirectories enter
        # the security update job without a package.json.
        # Single-directory npm blocks cover their directories through
        # their own entries, so those directories are not expected in
        # the enumerated list; each must still be manifest-backed and
        # must not double-cover an enumerated target.
        single_dirs = {
            path.lstrip("/") for path in npm_single_directories(CONFIG.read_text())
        }
        for directory in single_dirs:
            self.assertIn(
                directory,
                manifest_dirs,
                f"single-directory npm target has no tracked manifest: {directory}",
            )
        self.assertTrue(
            single_dirs.isdisjoint(targets),
            "single-directory npm targets must not duplicate enumerated targets",
        )
        expected = manifest_dirs - TARBALL_DIRS - BUN_DIRS - {"."} - single_dirs

        self.assertEqual(
            targets, expected, "npm directories must match tracked npm manifests"
        )
        for directory in TARBALL_DIRS:
            self.assertTrue(
                any(
                    path.startswith(f"{directory}/") or path == f"{directory}/**"
                    for path in exclusions
                ),
                f"tarball-built npm directory is not excluded: {directory}",
            )
        self.assertNotIn(
            ".", targets, "root npm discovery can select lock-only package directories"
        )

    def test_command_code_security_manifest_matches_its_lock_root(self):
        directory = ROOT / "pkgs" / "command-code"
        manifest = json.loads((directory / "package.json").read_text())
        lock = json.loads((directory / "package-lock.json").read_text())
        self.assertEqual(
            manifest,
            lock["packages"][""],
            "command-code's Dependabot manifest mirror must match the lock root",
        )

    def test_bun_targets_are_lockfile_backed_and_not_npm_targets(self):
        text = CONFIG.read_text()
        enumerated_targets = {
            path.lstrip("/") for path in list_values(bun_block(text), "directories")
        }
        single_dirs = {path.lstrip("/") for path in bun_single_directories(text)}
        bun_targets = enumerated_targets | single_dirs
        self.assertEqual(enumerated_targets, BUN_TARGETS - single_dirs)
        self.assertEqual(bun_targets, BUN_TARGETS)
        self.assertTrue(
            single_dirs.isdisjoint(enumerated_targets),
            "single-directory Bun targets must not duplicate enumerated targets",
        )
        self.assertTrue(
            bun_targets.isdisjoint(
                {
                    path.lstrip("/")
                    for path in list_values(npm_block(text), "directories")
                }
                | {path.lstrip("/") for path in npm_single_directories(text)}
            ),
            "Bun targets must not also be configured for npm",
        )
        for directory in single_dirs:
            self.assertTrue(
                (ROOT / directory / "bun.lock").is_file(),
                f"single-directory Bun target has no bun.lock: {directory}",
            )
        for directory in bun_targets:
            self.assertTrue(
                (ROOT / directory / "bun.lock").is_file(),
                f"Bun target has no bun.lock: {directory}",
            )

    def test_no_npm_target_is_managed_by_bun_alone(self):
        # #18271: a directory with a bun.lock and no npm, yarn or pnpm
        # lockfile fails the whole grouped npm_and_yarn job with
        # misconfigured_tooling; it belongs in the bun block.
        text = CONFIG.read_text()
        npm_targets = {
            path.lstrip("/") for path in list_values(npm_block(text), "directories")
        } | {path.lstrip("/") for path in npm_single_directories(text)}
        npm_locks = ("package-lock.json", "yarn.lock", "pnpm-lock.yaml")
        for directory in sorted(npm_targets):
            base = ROOT / directory
            if (base / "bun.lock").is_file() or (base / "bun.lockb").is_file():
                self.assertTrue(
                    any((base / lock).is_file() for lock in npm_locks),
                    f"npm target has only a Bun lockfile: {directory}",
                )


if __name__ == "__main__":
    unittest.main()
