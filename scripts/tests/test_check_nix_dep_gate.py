#!/usr/bin/env python3
"""Contract tests for check-nix-dep-gate.sh (#14195).

Named oracle:
  - Nix fixed-output derivation pin contract (#14195): Go `vendorHash`,
    npm `npmDepsHash`, non-crane Cargo `cargoHash`, and `flake.lock` inputs
    MUST fail closed (exit 1) when changed without a non-comment hash-bearing
    update in their companion Nix file (or lockfile refresh).
  - Crane `cargoLock = ./Cargo.lock` + `outputHashesAttrs` contract
    (`pkgs/id/default.nix`): `crates.io` registry crates carry their own
    checksums in `Cargo.lock` and require no `default.nix` change, whereas any
    `git+` source change in `Cargo.lock`, any `git=`/`rev=`/`branch=`/`tag=`
    change in `pkgs/id/**/Cargo.toml`, or adding/deleting `Cargo.lock` MUST
    still require a hash-bearing refresh in `pkgs/id/default.nix`.

Tests build throwaway git repos (branch `base`, change on `head`) so
they never depend on the real tree's git state.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "check-nix-dep-gate.sh"


def run_gate(args, env=None):
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        check=False,
        env=env,
    )


def make_repo(files):
    """Create a git repo with `files` committed on main, return (tmp, repo).

    Caller must commit changes on top to form the diff head.
    """
    tmp = tempfile.TemporaryDirectory(prefix="nix-dep-gate-")
    repo = Path(tmp.name)
    subprocess.run(["git", "init", "-q", "-b", "main", str(repo)], check=True)
    subprocess.run(
        ["git", "-C", str(repo), "config", "user.email", "gate@test"],
        check=True,
    )
    subprocess.run(["git", "-C", str(repo), "config", "user.name", "gate"], check=True)
    for rel, content in files.items():
        p = repo / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content)
        subprocess.run(["git", "-C", str(repo), "add", rel], check=True)
    subprocess.run(["git", "-C", str(repo), "commit", "-qm", "base"], check=True)
    # Mark the base commit so later commits on main form a diff against it.
    subprocess.run(["git", "-C", str(repo), "branch", "base"], check=True)
    return tmp, repo


def commit_all(repo, message):
    subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(repo), "commit", "-qm", message], check=True)


OLD_GIT_REV = "1111111111111111111111111111111111111111"
NEW_GIT_REV = "2222222222222222222222222222222222222222"
OLD_SRI_HASH = "sha256-BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB="
NEW_SRI_HASH = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="

BASE_CARGO_TOML = (
    '[package]\nname = "id"\nversion = "0.1.0"\n\n'
    "[dependencies]\n"
    'rpassword = "7"\n'
    'p2panda-core = { git = "https://github.com/dezren39/p2panda", '
    f'rev = "{OLD_GIT_REV}" }}\n'
)

BASE_MEMBER_CARGO_TOML = (
    '[package]\nname = "id-cli"\nversion = "0.1.0"\n\n'
    "[dependencies]\n"
    'rpassword = "7"\n'
    'p2panda-core = { git = "https://github.com/dezren39/p2panda", '
    f'rev = "{OLD_GIT_REV}" }}\n'
)

BASE_CARGO_LOCK = (
    "version = 3\n\n"
    "[[package]]\n"
    'name = "rpassword"\n'
    'version = "7.4.0"\n'
    'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
    'checksum = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"\n\n'
    "[[package]]\n"
    'name = "p2panda-core"\n'
    'version = "0.1.0"\n'
    f'source = "git+https://github.com/dezren39/p2panda?rev={OLD_GIT_REV}#{OLD_GIT_REV}"\n'
)

BASE_CRANE_DEFAULT_NIX = (
    "{\n"
    "  cargoLock = ./Cargo.lock;\n"
    "  outputHashesAttrs = {\n"
    f'    "git+https://github.com/dezren39/p2panda?rev={OLD_GIT_REV}#{OLD_GIT_REV}" =\n'
    f'      "{OLD_SRI_HASH}";\n'
    "  };\n"
    "}\n"
)

BASE_FILES = {
    "pkgs/mcpx/go.mod": "module mcpx\n",
    "pkgs/mcpx/go.sum": "sums\n",
    "pkgs/mcpx/package.nix": '{ vendorHash = "sha256-old"; }\n',
    "pkgs/grok-cli/package.json": '{"name":"grok"}\n',
    "pkgs/grok-cli/package-lock.json": '{"lockfileVersion":3}\n',
    "pkgs/grok-cli/default.nix": '{ npmDepsHash = "sha256-old"; }\n',
    "pkgs/id/Cargo.toml": BASE_CARGO_TOML,
    "pkgs/id/crates/id-cli/Cargo.toml": BASE_MEMBER_CARGO_TOML,
    "pkgs/id/Cargo.lock": BASE_CARGO_LOCK,
    "pkgs/id/default.nix": BASE_CRANE_DEFAULT_NIX,
    "pkgs/id/flake.nix": "{ inputs = {}; }\n",
    "pkgs/id/flake.lock": "{ nodes = {}; }\n",
    "pkgs/cold-store-reaper/worker/package.json": '{"name":"w"}\n',
    "pkgs/cold-store-reaper/worker/package-lock.json": '{"lockfileVersion":3}\n',
    "pkgs/cold-store-reaper/worker/package.nix": '{ npmDepsHash = "sha256-old"; }\n',
}


class TestCheckNixDepGate(unittest.TestCase):
    def test_clean_tree_passes(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "README.md").write_text("docs\n")
            commit_all(repo, "docs only")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Nix dependency gate OK", result.stdout)
        finally:
            tmp.cleanup()

    def test_stale_go_bump_fails(self):
        """go.mod without package.nix: the mcpx vendorHash instance (#14051)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/mcpx/go.mod").write_text("module mcpx\n// bump\n")
            commit_all(repo, "bump go dep")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/mcpx", result.stderr)
            self.assertIn("vendorHash", result.stderr)
            self.assertIn("14195", result.stderr)
        finally:
            tmp.cleanup()

    def test_refreshed_go_bump_passes(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/mcpx/go.mod").write_text("module mcpx\n// bump\n")
            (repo / "pkgs/mcpx/package.nix").write_text(
                '{ vendorHash = "sha256-new"; }\n'
            )
            commit_all(repo, "bump go dep + refresh hash")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("pkgs/mcpx/package.nix", result.stdout)
        finally:
            tmp.cleanup()

    def test_stale_npm_bump_fails(self):
        """package-lock.json without default.nix: the grok-cli instance."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/grok-cli/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump npm dep")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/grok-cli", result.stderr)
            self.assertIn("npmDepsHash", result.stderr)
        finally:
            tmp.cleanup()

    def test_stale_cargo_bump_fails(self):
        """Oracle: bumping a git+ source in pkgs/id/Cargo.lock without refreshing
        outputHashesAttrs in pkgs/id/default.nix must fail closed (exit 1)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.lock").write_text(
                BASE_CARGO_LOCK.replace(OLD_GIT_REV, NEW_GIT_REV)
            )
            commit_all(repo, "bump cargo git dep without nix refresh")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
            self.assertIn("14195", result.stderr)
        finally:
            tmp.cleanup()

    def test_crane_registry_only_cargo_bump_passes(self):
        """Oracle: crane `cargoLock = ./Cargo.lock` reads crates.io checksums
        directly from Cargo.lock; a registry-only bump in Cargo.toml + member
        Cargo.toml + Cargo.lock (zero git+/git= changes) requires no
        pkgs/id/default.nix refresh and passes (exit 0)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.toml").write_text(
                BASE_CARGO_TOML.replace('rpassword = "7"', 'rpassword = "8"')
            )
            (repo / "pkgs/id/crates/id-cli/Cargo.toml").write_text(
                BASE_MEMBER_CARGO_TOML.replace('rpassword = "7"', 'rpassword = "8"')
            )
            (repo / "pkgs/id/Cargo.lock").write_text(
                BASE_CARGO_LOCK.replace(
                    'version = "7.4.0"', 'version = "8.0.0"'
                ).replace(
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                )
            )
            commit_all(repo, "bump crates.io registry deps only")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Dep gate OK:", result.stdout)
            self.assertIn("registry-only", result.stdout)
        finally:
            tmp.cleanup()

    def test_crane_git_source_bump_without_nix_refresh_fails(self):
        """Oracle: a git+ source rev bump in pkgs/id/Cargo.lock (even with a
        comment-only touch to pkgs/id/default.nix) must fail closed (exit 1)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.lock").write_text(
                BASE_CARGO_LOCK.replace(OLD_GIT_REV, NEW_GIT_REV)
            )
            (repo / "pkgs/id/default.nix").write_text(
                f"# comment mentioning {NEW_SRI_HASH}\n" + BASE_CRANE_DEFAULT_NIX
            )
            commit_all(repo, "bump git+ rev with comment-only default.nix")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
            self.assertIn("14195", result.stderr)
        finally:
            tmp.cleanup()

    def test_crane_git_source_bump_with_output_hashes_refresh_passes(self):
        """Oracle: updating a git+ source rev in pkgs/id/Cargo.lock alongside
        its refreshed SRI outputHashesAttrs pin in pkgs/id/default.nix passes (exit 0)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.lock").write_text(
                BASE_CARGO_LOCK.replace(OLD_GIT_REV, NEW_GIT_REV)
            )
            (repo / "pkgs/id/default.nix").write_text(
                BASE_CRANE_DEFAULT_NIX.replace(OLD_GIT_REV, NEW_GIT_REV).replace(
                    OLD_SRI_HASH, NEW_SRI_HASH
                )
            )
            commit_all(repo, "bump git+ rev and refresh crane outputHashesAttrs")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("pkgs/id/default.nix", result.stdout)
        finally:
            tmp.cleanup()

    def test_crane_cargo_toml_git_spec_change_without_nix_refresh_fails(self):
        """Oracle: changing a `git =`/`rev =` dependency spec in pkgs/id/Cargo.toml
        or a workspace member pkgs/id/crates/*/Cargo.toml without refreshing
        pkgs/id/default.nix must fail closed (exit 1)."""
        # Case 1: root pkgs/id/Cargo.toml git rev change
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.toml").write_text(
                BASE_CARGO_TOML.replace(OLD_GIT_REV, NEW_GIT_REV)
            )
            commit_all(repo, "bump git rev in root Cargo.toml")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
        finally:
            tmp.cleanup()

        # Case 2: workspace member pkgs/id/crates/id-cli/Cargo.toml git rev change
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/crates/id-cli/Cargo.toml").write_text(
                BASE_MEMBER_CARGO_TOML.replace(OLD_GIT_REV, NEW_GIT_REV)
            )
            commit_all(repo, "bump git rev in member Cargo.toml")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
        finally:
            tmp.cleanup()

    def test_crane_cargolock_deleted_fails_closed(self):
        """Oracle: deleting pkgs/id/Cargo.lock without refreshing pkgs/id/default.nix
        must fail closed (exit 1)."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/Cargo.lock").unlink()
            commit_all(repo, "delete Cargo.lock")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
        finally:
            tmp.cleanup()

    def test_non_crane_cargohash_derivation_fails_closed_on_registry_bump(self):
        """Oracle: if pkgs/id/default.nix uses buildRustPackage `cargoHash`
        (non-crane), even a crates.io registry-only Cargo.lock bump invalidates
        cargoHash and must fail closed (exit 1) without a default.nix refresh."""
        non_crane_files = dict(
            BASE_FILES,
            **{"pkgs/id/default.nix": f'{{ cargoHash = "{OLD_SRI_HASH}"; }}\n'},
        )
        tmp, repo = make_repo(non_crane_files)
        try:
            (repo / "pkgs/id/Cargo.lock").write_text(
                BASE_CARGO_LOCK.replace('version = "7.4.0"', 'version = "8.0.0"')
            )
            commit_all(repo, "registry bump on non-crane cargoHash derivation")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/id", result.stderr)
        finally:
            tmp.cleanup()

    def test_standalone_flake_lock_gate(self):
        """flake.nix without flake.lock fails; the pair passes."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/id/flake.nix").write_text("{ inputs = { x = {}; }; }\n")
            commit_all(repo, "bump flake input")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("flake.lock", result.stderr)

            (repo / "pkgs/id/flake.lock").write_text("{ nodes = { x = {}; }; }\n")
            commit_all(repo, "re-lock")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 0, result.stderr)
        finally:
            tmp.cleanup()

    def test_nested_lockfile_covered(self):
        """Nested lockfiles (pkgs/cold-store-reaper/worker) are gated."""
        tmp, repo = make_repo(BASE_FILES)
        try:
            (repo / "pkgs/cold-store-reaper/worker/package-lock.json").write_text(
                '{"lockfileVersion":3,"bump":true}\n'
            )
            commit_all(repo, "bump nested npm dep")
            result = run_gate(["--repo", str(repo), "--base", "base"])
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn("pkgs/cold-store-reaper/worker", result.stderr)
        finally:
            tmp.cleanup()

    def test_poisoned_git_env_does_not_redirect(self):
        """#24142: GIT_COMMON_DIR (and friends) must not steer the
        gate diff to a decoy repo; stale bump still judged."""
        tmp, repo = make_repo(BASE_FILES)
        decoy_tmp = tempfile.TemporaryDirectory(prefix="nix-dep-decoy-")
        try:
            decoy = Path(decoy_tmp.name)
            subprocess.run(["git", "init", "-q", "-b", "main", str(decoy)], check=True)
            (repo / "pkgs/mcpx/go.mod").write_text("module mcpx\n// bump\n")
            commit_all(repo, "bump go dep")
            env = dict(
                os.environ,
                GIT_DIR=str(decoy / ".git"),
                GIT_WORK_TREE=str(decoy),
                GIT_INDEX_FILE=str(decoy / ".git/index"),
                GIT_OBJECT_DIRECTORY=str(decoy / ".git/objects"),
                GIT_ALTERNATE_OBJECT_DIRECTORIES=str(decoy / ".git/objects"),
                GIT_COMMON_DIR=str(decoy / ".git"),
            )
            result = run_gate(["--repo", str(repo), "--base", "base"], env=env)
            self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
            self.assertIn("pkgs/mcpx", result.stderr)
        finally:
            decoy_tmp.cleanup()
            tmp.cleanup()

    def test_unknown_option_fails_closed(self):
        result = run_gate(["--bogus"])
        self.assertEqual(result.returncode, 2)
        self.assertIn("Unknown option", result.stderr)

    def test_valueless_option_fails_closed(self):
        result = run_gate(["--base"])
        self.assertEqual(result.returncode, 2)

    def test_positional_refused(self):
        result = run_gate(["main"])
        self.assertEqual(result.returncode, 2)
        self.assertIn("Unexpected positional", result.stderr)

    def test_uncomputable_diff_fails_closed(self):
        tmp, repo = make_repo(BASE_FILES)
        try:
            result = run_gate(
                ["--repo", str(repo), "--base", "no-such-ref", "--head", "HEAD"]
            )
            self.assertEqual(result.returncode, 2)
            self.assertIn("failing closed", result.stderr)
        finally:
            tmp.cleanup()

    def test_list_names_coverage(self):
        result = run_gate(["--list"])
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in (
            "pkgs/mcpx",
            "pkgs/grok-cli",
            "pkgs/id",
            "pkgs/supergateway",
            "pkgs/cold-store-reaper/worker",
            "flake.lock",
        ):
            self.assertIn(name, result.stdout)


if __name__ == "__main__":
    unittest.main()
