#!/usr/bin/env python3
"""Contract tests for refresh-nix-dep-pins.sh (#14195 bullet 2).

The refresh script is the gate's repair companion: where
check-nix-dep-gate.sh fails a bump that landed without its pinned
Nix hash, refresh-nix-dep-pins.sh regenerates the stale pins.

Oracle: for an npm row, the refreshed pin is exactly the SRI hash the
prefetch tool computes from the row's package-lock.json (the tests
inject a fake prefetcher with a known output, so the oracle is the
tool contract, not the script's own arithmetic). For the flake-lock
row, the oracle is that `nix flake lock` ran in pkgs/id. For go/cargo
rows, the oracle is an explicit MANUAL report with the pin untouched.

Tests build throwaway git repos carrying the real gate + refresh
scripts, so coverage comes from the production gate table.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "refresh-nix-dep-pins.sh"
GATE = ROOT / "scripts" / "check-nix-dep-gate.sh"

FAKE_HASH = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
OLD_HASH = "sha256-BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB="


def run_refresh(args, env=None):
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        check=False,
        env=env,
    )


def make_repo(files):
    """Git repo on branch main with `files` committed; branch `base`
    marks the base commit. Both production scripts are installed."""
    tmp = tempfile.TemporaryDirectory(prefix="nix-dep-refresh-")
    repo = Path(tmp.name)
    subprocess.run(["git", "init", "-q", "-b", "main", str(repo)], check=True)
    subprocess.run(
        ["git", "-C", str(repo), "config", "user.email", "refresh@test"],
        check=True,
    )
    subprocess.run(
        ["git", "-C", str(repo), "config", "user.name", "refresh"], check=True
    )
    scripts = repo / "scripts"
    scripts.mkdir(parents=True)
    shutil.copy(GATE, scripts / "check-nix-dep-gate.sh")
    shutil.copy(SCRIPT, scripts / "refresh-nix-dep-pins.sh")
    for rel, content in files.items():
        p = repo / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content)
        subprocess.run(["git", "-C", str(repo), "add", rel], check=True)
    subprocess.run(["git", "-C", str(repo), "add", "scripts"], check=True)
    subprocess.run(["git", "-C", str(repo), "commit", "-qm", "base"], check=True)
    subprocess.run(["git", "-C", str(repo), "branch", "base"], check=True)
    return tmp, repo


def commit_all(repo, message):
    subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(repo), "commit", "-qm", message], check=True)


def write_shim(repo, name, body):
    shim = repo / name
    shim.write_text("#!/usr/bin/env bash\n" + body)
    shim.chmod(0o755)
    return shim


BASE_FILES = {
    "pkgs/mcpx/go.mod": "module mcpx\n",
    "pkgs/mcpx/go.sum": "sums\n",
    "pkgs/mcpx/package.nix": '{ vendorHash = "%s"; }\n' % OLD_HASH,
    "pkgs/wrangler/package.json": '{"name":"wrangler"}\n',
    "pkgs/wrangler/package-lock.json": '{"lockfileVersion":3}\n',
    "pkgs/wrangler/default.nix": '{ npmDepsHash = "%s"; }\n' % OLD_HASH,
    "pkgs/cf/package.json": '{"name":"cf"}\n',
    "pkgs/cf/package-lock.json": '{"lockfileVersion":3}\n',
    "pkgs/cf/default.nix": (
        '{\n  npmDepsFetcherVersion = 2;\n  npmDepsHash = "%s";\n}\n' % OLD_HASH
    ),
    "pkgs/id/Cargo.toml": "[package]\n",
    "pkgs/id/Cargo.lock": "lock\n",
    "pkgs/id/default.nix": '{ hash = "%s"; }\n' % OLD_HASH,
    "pkgs/id/flake.nix": "{ inputs = {}; }\n",
    "pkgs/id/flake.lock": "{ nodes = {}; }\n",
}


def fake_prefetch(repo, hash_value=FAKE_HASH):
    return write_shim(
        repo,
        "fake-prefetch",
        'echo "$@" >> "${FAKE_ARGS_FILE:-/dev/null}"\n'
        'echo "prefetching $1" >&2\n'
        "printf '%%s\\n' '%s'\n" % hash_value,
    )


class TestRefreshNixDepPins(unittest.TestCase):
    def test_stale_npm_bump_is_refreshed(self):
        """The grok-cli/wrangler instance class: lockfile bumped, pin
        stale -> refresh writes the prefetcher's hash, gate passes."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = fake_prefetch(repo)
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--prefetch-cmd", str(shim)]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Refreshed: pkgs/wrangler", result.stdout)
            content = (repo / "pkgs/wrangler/default.nix").read_text()
            self.assertIn(FAKE_HASH, content)
            self.assertNotIn(OLD_HASH, content)
            # The gate is the acceptance oracle: once the refresh is
            # committed alongside the bump, the gate must pass.
            commit_all(repo, "refresh pin")
            gate = subprocess.run(
                [
                    "bash",
                    str(repo / "scripts/check-nix-dep-gate.sh"),
                    "--repo",
                    str(repo),
                    "--base",
                    "base",
                ],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(gate.returncode, 0, gate.stderr)
        finally:
            tmp.cleanup()

    def test_fresh_pin_untouched(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = fake_prefetch(repo, hash_value=OLD_HASH)
            before = (repo / "pkgs/wrangler/default.nix").read_text()
            result = run_refresh(
                [
                    "--repo",
                    str(repo),
                    "--base",
                    "base",
                    "--only",
                    "pkgs/wrangler",
                    "--prefetch-cmd",
                    str(shim),
                ]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Pin fresh: pkgs/wrangler", result.stdout)
            self.assertEqual((repo / "pkgs/wrangler/default.nix").read_text(), before)
        finally:
            tmp.cleanup()

    def test_dry_run_writes_nothing(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = fake_prefetch(repo)
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            before = (repo / "pkgs/wrangler/default.nix").read_text()
            result = run_refresh(
                [
                    "--repo",
                    str(repo),
                    "--base",
                    "base",
                    "--dry-run",
                    "--prefetch-cmd",
                    str(shim),
                ]
            )
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("Would refresh: pkgs/wrangler", result.stdout)
            self.assertEqual((repo / "pkgs/wrangler/default.nix").read_text(), before)
        finally:
            tmp.cleanup()

    def test_go_row_reports_manual(self):
        """vendorHash has no standalone prefetcher: explicit MANUAL,
        pin untouched, exit 1 (never a guessed hash)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/mcpx/go.mod").write_text("module mcpx\n// bump\n")
            commit_all(repo, "bump go dep")
            result = run_refresh(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("MANUAL", result.stderr)
            self.assertIn("pkgs/mcpx", result.stderr)
            self.assertIn(OLD_HASH, (repo / "pkgs/mcpx/package.nix").read_text())
        finally:
            tmp.cleanup()

    def test_flake_lock_row_relocked(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            nix = write_shim(
                repo,
                "fake-nix",
                'if [ "$1" = "flake" ] && [ "$2" = "lock" ]; then\n'
                '  echo "relocked" >> flake.lock\n'
                "fi\n",
            )
            (repo / "pkgs/id/flake.nix").write_text("{ inputs = { x = {}; }; }\n")
            commit_all(repo, "bump flake input")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--nix-cmd", str(nix)]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Refreshed: pkgs/id/flake.lock", result.stdout)
            self.assertIn("relocked", (repo / "pkgs/id/flake.lock").read_text())
        finally:
            tmp.cleanup()

    def test_prefetch_failure_leaves_pin(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = write_shim(
                repo,
                "fake-prefetch",
                "printf '%s\\n' '" + FAKE_HASH + "'\n"
                "echo 'cache file unavailable for the lockfile' >&2\n"
                "exit 1\n",
            )
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--prefetch-cmd", str(shim)]
            )
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("FAILED", result.stderr)
            self.assertIn("exited 1", result.stderr)
            self.assertIn("cache file unavailable for the lockfile", result.stderr)
            self.assertIn(OLD_HASH, (repo / "pkgs/wrangler/default.nix").read_text())
        finally:
            tmp.cleanup()

    def test_labeled_sri_output_is_extracted_without_guessing(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = write_shim(
                repo,
                "fake-prefetch",
                "printf 'prefetch-npm-deps result: %s\\n' '" + FAKE_HASH + "'\n",
            )
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--prefetch-cmd", str(shim)]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Refreshed: pkgs/wrangler", result.stdout)
            content = (repo / "pkgs/wrangler/default.nix").read_text()
            self.assertIn(FAKE_HASH, content)
            self.assertNotIn(OLD_HASH, content)
        finally:
            tmp.cleanup()

    def test_success_without_an_sri_hash_is_actionable_and_leaves_pin(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = write_shim(
                repo,
                "fake-prefetch",
                "echo 'prefetch produced diagnostic-only output'\n"
                "echo 'hash: sha256-not-a-real-hash'\n"
                "echo 'lockfile source could not be read' >&2\n",
            )
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--prefetch-cmd", str(shim)]
            )
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("completed without a usable SRI hash", result.stderr)
            self.assertIn("prefetch produced diagnostic-only output", result.stderr)
            self.assertIn("sha256-not-a-real-hash", result.stderr)
            self.assertIn("lockfile source could not be read", result.stderr)
            self.assertIn(OLD_HASH, (repo / "pkgs/wrangler/default.nix").read_text())
        finally:
            tmp.cleanup()

    def test_long_prefetch_diagnostics_keep_the_final_error(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = write_shim(
                repo,
                "fake-prefetch",
                "for i in 1 2 3 4 5 6 7 8; do\n"
                "  printf 'copying dependency path %0120d\\n' \"$i\" >&2\n"
                "done\n"
                "echo 'Error: No such file or directory (os error 2)' >&2\n"
                "exit 1\n",
            )
            (repo / "pkgs/wrangler/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_refresh(
                ["--repo", str(repo), "--base", "base", "--prefetch-cmd", str(shim)]
            )
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("No such file or directory", result.stderr)
            self.assertIn(OLD_HASH, (repo / "pkgs/wrangler/default.nix").read_text())
        finally:
            tmp.cleanup()

    def test_fetcher_version_passed(self):
        """A companion pinning npmDepsFetcherVersion gets the matching
        environment variable (the pkgs/cf case)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            shim = write_shim(
                repo,
                "fake-prefetch-version",
                'printf "args:%%s\\nversion:%%s\\n" "$*" "${NPM_FETCHER_VERSION:-unset}" '
                '>> "$FAKE_ARGS_FILE"\n'
                "printf '%%s\\n' '%s'\n" % FAKE_HASH,
            )
            args_file = repo / "prefetch-args.txt"
            args_file.write_text("")
            env = dict(os.environ, FAKE_ARGS_FILE=str(args_file))
            result = run_refresh(
                [
                    "--repo",
                    str(repo),
                    "--base",
                    "base",
                    "--only",
                    "pkgs/cf",
                    "--prefetch-cmd",
                    str(shim),
                ],
                env=env,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            recorded = args_file.read_text()
            self.assertIn(f"args:{repo}/pkgs/cf/package-lock.json", recorded)
            self.assertIn("version:2", recorded)
        finally:
            tmp.cleanup()

    def test_unknown_option_fails_closed(self):
        with tempfile.TemporaryDirectory(prefix="refresh-path-contract-") as scratch:
            bindir = Path(scratch) / "bin"
            bindir.mkdir()
            marker = Path(scratch) / "dirname-was-run"
            shim = bindir / "dirname"
            shim.write_text(
                "#!/bin/sh\n"
                "printf bad > \"$REFRESH_DENIED_SUBPROCESS_MARKER\"\n"
                "exec /usr/bin/dirname \"$@\"\n"
            )
            shim.chmod(0o755)
            env = dict(
                os.environ,
                PATH=f"{bindir}:/usr/bin:/bin",
                REFRESH_DENIED_SUBPROCESS_MARKER=str(marker),
            )
            result = run_refresh(["--bogus"], env=env)
        self.assertEqual(result.returncode, 2)
        self.assertIn("Unknown option", result.stderr)
        self.assertFalse(marker.exists(), "strict usage rejection must precede subprocess path lookup")

    def test_positional_refused(self):
        result = run_refresh(["main"])
        self.assertEqual(result.returncode, 2)
        self.assertIn("Unexpected positional", result.stderr)

    def test_uncomputable_diff_fails_closed(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            result = run_refresh(["--repo", str(repo), "--base", "no-such-ref"])
            self.assertEqual(result.returncode, 2)
            self.assertIn("failing closed", result.stderr)
        finally:
            tmp.cleanup()

    def test_list_maps_every_gate_row(self):
        """Every row the gate covers has a refresh mode (no UNMAPPED)
        — a new gate row without refresh metadata fails this test."""
        result = run_refresh(["--list"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("UNMAPPED", result.stdout)
        for name in (
            "pkgs/mcpx",
            "pkgs/grok-cli",
            "pkgs/wrangler",
            "pkgs/cf",
            "pkgs/id",
            "pkgs/cold-store-reaper/worker",
        ):
            self.assertIn(name, result.stdout)


if __name__ == "__main__":
    unittest.main()
