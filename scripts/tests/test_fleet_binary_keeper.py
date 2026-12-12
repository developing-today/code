#!/usr/bin/env python3
"""Contract tests for scripts/muse/fleet-binary-keeper.sh (#14999).

Oracle: the .sha256 asset published with the newest fleet-static-*
release is the ground truth for what the installed fleet binary must
hash to. The keeper must leave the target byte-identical on a match,
replace it with the verified asset on drift only when both gates allow,
and never touch it when the download fails verification, no fleet-static
release exists, or the gate model denies/has unknown state. Gate denial
also preserves the existing keeper-prev backup and publishes pending state.

A fake `gh` on PATH serves canned releases and assets from a fixture
directory, applying the keeper's documented selection (newest
fleet-static-* tag by published_at; other release families ignored)
and recording every invocation, so the tests can also assert what the
keeper did *not* ask for. Argument-contract cases (#3352) assert usage
errors land before gh is ever invoked.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
KEEPER = ROOT / "scripts" / "muse" / "fleet-binary-keeper.sh"
ASSET = "fleet-x86_64-linux-musl"

FAKE_GH = r"""
import json, os, shutil, sys
from pathlib import Path

home = Path(os.environ["FAKE_GH_HOME"])
with (home / "calls.log").open("a") as fh:
    fh.write(" ".join(sys.argv[1:]) + "\n")

args = sys.argv[1:]
if args[0] == "api":
    jq = args[args.index("--jq") + 1] if "--jq" in args else ""
    assert "fleet-static-" in jq and "published_at" in jq, \
        "keeper's release selection must filter fleet-static-* by published_at"
    releases = json.loads((home / "releases.json").read_text())
    fleet = [r for r in releases if r["tag_name"].startswith("fleet-static-")]
    fleet.sort(key=lambda r: r["published_at"])
    print(fleet[-1]["tag_name"] if fleet else "")
    sys.exit(0)
if args[0] == "release" and args[1] == "download":
    tag = args[2]
    pattern = args[args.index("-p") + 1]
    out = args[args.index("-O") + 1]
    src = home / tag / pattern
    if not src.exists():
        print(f"fake gh: no asset {pattern} for {tag}", file=sys.stderr)
        sys.exit(1)
    if out == "-":
        sys.stdout.buffer.write(src.read_bytes())
    else:
        shutil.copyfile(src, out)
    sys.exit(0)
print(f"fake gh: unhandled argv {args}", file=sys.stderr)
sys.exit(1)
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class KeeperTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="fleet-binary-keeper-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.gh_home = self.tmp / "gh"
        self.gh_home.mkdir()
        self.bin_dir = self.tmp / "bin"
        self.bin_dir.mkdir()
        fake = self.bin_dir / "gh"
        fake.write_text("#!/usr/bin/env python3\n" + FAKE_GH)
        fake.chmod(0o755)
        self.target = self.tmp / "tools" / "fleet"
        self.target.parent.mkdir(parents=True)
        self.log_file = self.tmp / "state" / "keeper.log"
        self.state_file = self.tmp / "state" / "keeper.state"

    # -- fixture helpers -------------------------------------------------
    def serve_release(self, tag, published_at, asset_bytes, *, sum_bytes=None):
        """Register one release; its assets land under gh_home/<tag>/."""
        rel_dir = self.gh_home / tag
        rel_dir.mkdir(parents=True, exist_ok=True)
        (rel_dir / ASSET).write_bytes(asset_bytes)
        digest = sha256(asset_bytes) if sum_bytes is None else sum_bytes
        (rel_dir / f"{ASSET}.sha256").write_text(f"{digest}  {ASSET}\n")
        releases = []
        index = self.gh_home / "releases.json"
        if index.exists():
            releases = json.loads(index.read_text())
        releases.append({"tag_name": tag, "published_at": published_at})
        index.write_text(json.dumps(releases))

    def serve_decoys(self):
        """A newer non-fleet release and an older fleet-static release,
        both of which the keeper must ignore in favour of the newest
        fleet-static one served by each test."""
        self.serve_release(
            "pm-console-android-v999", "2026-11-25T09:00:00Z", b"android"
        )
        self.serve_release(
            "fleet-static-aaaaaaa", "2026-11-20T05:41:00Z", b"stale fleet"
        )

    def run_keeper(
        self,
        *extra,
        target_bytes=None,
        health_command='test -x "$KEEPER_TARGET"',
        broker_command="printf '%s' '{\"refreshing\":false}'",
        window_command="true",
    ):
        if target_bytes is not None:
            self.target.write_bytes(target_bytes)
        env = dict(os.environ)
        env["PATH"] = f"{self.bin_dir}:{os.environ['PATH']}"
        env["FAKE_GH_HOME"] = str(self.gh_home)
        argv = [
            "bash",
            str(KEEPER),
            "--target",
            str(self.target),
            "--log-file",
            str(self.log_file),
            "--state-file",
            str(self.state_file),
            "--health-command",
            health_command,
        ]
        if broker_command is not None:
            argv += ["--broker-health-command", broker_command]
        if window_command is not None:
            argv += ["--safe-window-command", window_command]
        argv += extra
        return subprocess.run(
            argv,
            capture_output=True,
            text=True,
            env=env,
            timeout=60,
        )

    def calls(self):
        log = self.gh_home / "calls.log"
        return log.read_text() if log.exists() else ""

    def keeper_log(self):
        return self.log_file.read_text() if self.log_file.exists() else ""

    # -- cases ------------------------------------------------------------
    def test_gate_model_preserves_target_and_previous_on_every_denial(self):
        """Oracle: gate model below; every denial preserves both binary files.

        Broker must be a successful JSON object with boolean refreshing=false;
        only then can a successful window permit the checksum-verified swap.
        """
        cases = [
            (None, None, "deferred-health"),
            (None, "true", "deferred-health"),
            ("printf '%s' '{\"refreshing\":false}'", None, "deferred-window"),
            ("printf '%s' '{\"refreshing\":true}'", "true", "deferred-refresh"),
            ("false", "true", "deferred-health"),
            ("printf '%s' '{\"refreshing\":false}'; exit 7", "true", "deferred-health"),
            ("printf '%s' '{\"refreshing\":false}'", "false", "deferred-window"),
        ]
        for value in [
            "",
            "oops",
            "null",
            "[]",
            "false",
            "{}",
            '{"refreshing":"false"}',
            '{"refreshing":null}',
            '{"refreshing":0}',
            '{"refreshing":1}',
            '{"refreshing":false} trailing',
        ]:
            cases.append(("printf '%s' " + repr(value), "true", "deferred-health"))
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        previous = Path(str(self.target) + ".keeper-prev")
        for broker, window, status in cases:
            with self.subTest(broker=broker, window=window):
                previous.write_bytes(b"older backup")
                result = self.run_keeper(
                    target_bytes=b"running",
                    broker_command=broker,
                    window_command=window,
                )
                self.assertEqual(result.returncode, 4, result.stderr)
                self.assertEqual(self.target.read_bytes(), b"running")
                self.assertEqual(previous.read_bytes(), b"older backup")
                state = self.state_file.read_text()
                self.assertIn("status=" + status, state)
                self.assertIn("pending=fleet-static-test", state)
                self.assertIn("running=" + sha256(b"running"), state)
                self.assertIn("pin=" + sha256(b"new"), state)
                self.assertIn(status, self.keeper_log())
                self.assertEqual(
                    list(self.target.parent.glob(".fleet-binary-keeper.*")), []
                )

    def test_match_and_check_only_bypass_hooks(self):
        """Oracle: read-only paths never execute either hook, even if denied."""
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        marker = self.tmp / "hook-called"
        command = f"touch {marker}; exit 1"
        for extra, contents, code in [((), b"new", 0), (("--check-only",), b"old", 3)]:
            with self.subTest(extra=extra):
                result = self.run_keeper(
                    *extra,
                    target_bytes=contents,
                    broker_command=command,
                    window_command=command,
                )
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertFalse(marker.exists())
                result = self.run_keeper(
                    *extra,
                    target_bytes=contents,
                    broker_command=None,
                    window_command=None,
                )
                self.assertEqual(result.returncode, code, result.stderr)

    def test_gate_option_contract_table(self):
        """Oracle: all invalid syntaxes exit 2 before any subprocess or write."""
        sentinel = self.tmp / "subprocess-called"
        for name in ["dirname", "sed", "mkdir", "gh", "timeout", "python3"]:
            fake = self.bin_dir / name
            fake.write_text(
                f"#!{shutil.which('bash')}\nprintf called > '{sentinel}'\nexit 99\n"
            )
            fake.chmod(0o755)
        for option in ["--broker-health-command", "--safe-window-command"]:
            invalid = [
                (option,),
                (option, ""),
                (option + "=",),
                (option, "true", option + "=true"),
                (option + "=true", option, "true"),
                (option + "-typo=true",),
                (option, "--check-only"),
            ]
            for args in invalid:
                with self.subTest(args=args):
                    result = self.run_keeper(
                        *args, broker_command=None, window_command=None
                    )
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertFalse(sentinel.exists())
                    self.assertFalse(self.log_file.exists())
                    self.assertFalse(self.state_file.exists())

    def test_timeout_failures_defer_and_gate_order_is_broker_then_window(self):
        """Oracle: timeout exit 124 is unknown; window is not run after denial.

        Stub timeout avoids waiting, checks the bounded invocation contract,
        then delegates normal commands to bash.
        """
        fake = self.bin_dir / "timeout"
        fake.write_text(
            f"#!{shutil.which('bash')}\n"
            '[[ "$1" = --kill-after=2 && "$2" = 10 ]] || exit 99\n'
            'shift 2\n[[ "${*: -1}" = timeout-fixture ]] && exit 124\n'
            'exec "$@"\n'
        )
        fake.chmod(0o755)
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        marker = self.tmp / "window-called"
        for broker, window, status in [
            ("timeout-fixture", f"touch {marker}", "deferred-health"),
            (
                "printf '%s' '{\"refreshing\":false}'",
                "timeout-fixture",
                "deferred-window",
            ),
        ]:
            with self.subTest(status=status):
                result = self.run_keeper(
                    target_bytes=b"old", broker_command=broker, window_command=window
                )
                self.assertEqual(result.returncode, 4, result.stderr)
                self.assertEqual(self.target.read_bytes(), b"old")
                self.assertIn("status=" + status, self.state_file.read_text())
                self.assertFalse(marker.exists())

    def test_equals_hook_syntax_allows_upgrade(self):
        """Oracle: equals syntax has the same verified-upgrade behavior."""
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        result = self.run_keeper(
            "--broker-health-command=printf '%s' '{\"refreshing\":false}'",
            "--safe-window-command=true",
            target_bytes=b"old",
            broker_command=None,
            window_command=None,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"new")
        self.assertEqual(Path(str(self.target) + ".keeper-prev").read_bytes(), b"old")

    def test_match_leaves_target_and_skips_binary_download(self):
        self.serve_decoys()
        self.serve_release(
            "fleet-static-bbbbbbb", "2026-11-25T05:41:00Z", b"current fleet"
        )
        result = self.run_keeper(target_bytes=b"current fleet")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"current fleet")
        self.assertIn("match tag=fleet-static-bbbbbbb", self.keeper_log())
        # Only the .sha256 was fetched; the binary asset was not.
        self.assertIn(f"-p {ASSET}.sha256", self.calls())
        self.assertNotIn(f"-p {ASSET} ", self.calls() + " ")
        self.assertNotIn(f"-p {ASSET}\n", self.calls())

    def test_drift_restores_verified_asset(self):
        self.serve_decoys()
        self.serve_release(
            "fleet-static-bbbbbbb", "2026-11-25T05:41:00Z", b"current fleet"
        )
        result = self.run_keeper(target_bytes=b"stale fleet")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"current fleet")
        self.assertTrue(os.access(self.target, os.X_OK))
        self.assertIn("restored tag=fleet-static-bbbbbbb", self.keeper_log())

    def test_missing_target_is_installed(self):
        self.serve_release(
            "fleet-static-bbbbbbb", "2026-11-25T05:41:00Z", b"current fleet"
        )
        result = self.run_keeper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"current fleet")
        self.assertIn("restored tag=fleet-static-bbbbbbb", self.keeper_log())

    def test_failed_health_check_rolls_back_to_prior_binary(self):
        """A swapped-in binary whose health probe fails must not replace
        the running one (#18344): the retained prior is restored and the
        keeper exits 1 (oracle: the post-swap health command's exit)."""
        self.serve_release(
            "fleet-static-bbbbbbb", "2026-11-25T05:41:00Z", b"current fleet"
        )
        result = self.run_keeper(target_bytes=b"stale fleet", health_command="false")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"stale fleet")
        self.assertIn("failed its post-swap health check", self.keeper_log())

    def test_corrupt_download_never_touches_target(self):
        self.serve_release(
            "fleet-static-bbbbbbb",
            "2026-11-25T05:41:00Z",
            b"tampered bytes",
            sum_bytes=sha256(b"honest bytes"),
        )
        result = self.run_keeper(target_bytes=b"installed fleet")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"installed fleet")
        self.assertIn("failed sha256 verification", self.keeper_log())

    def test_check_only_reports_drift_without_restoring(self):
        self.serve_release(
            "fleet-static-bbbbbbb", "2026-11-25T05:41:00Z", b"current fleet"
        )
        result = self.run_keeper("--check-only", target_bytes=b"stale fleet")
        self.assertEqual(result.returncode, 3, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"stale fleet")
        self.assertIn("drift tag=fleet-static-bbbbbbb", self.keeper_log())

    def test_no_fleet_static_release_is_an_error(self):
        self.serve_release(
            "pm-console-android-v999", "2026-11-25T09:00:00Z", b"android"
        )
        result = self.run_keeper(target_bytes=b"installed fleet")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(self.target.read_bytes(), b"installed fleet")
        self.assertIn("no fleet-static-* release found", self.keeper_log())

    def test_unknown_flag_is_a_usage_error_before_any_gh_call(self):
        result = self.run_keeper("--bogus")
        self.assertEqual(result.returncode, 2)
        self.assertIn("unknown flag --bogus", result.stderr)
        self.assertEqual(self.calls(), "")

    def test_duplicate_option_is_a_usage_error(self):
        result = self.run_keeper("--repo", "a/b", "--repo=c/d")
        self.assertEqual(result.returncode, 2)
        self.assertIn("duplicate --repo", result.stderr)
        self.assertEqual(self.calls(), "")

    def test_valueless_option_is_a_usage_error(self):
        result = self.run_keeper("--target=")
        self.assertEqual(result.returncode, 2)
        self.assertIn("--target requires a non-empty value", result.stderr)
        self.assertEqual(self.calls(), "")

    def test_empty_mktemp_state_write_fails_by_name(self):
        """#24181: empty-exit-0 mktemp on the match path must fail named.

        Oracle: exit 1 naming the state temp file, target byte-identical,
        and no census state file published.
        """
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        shim = self.bin_dir / "mktemp"
        shim.write_text("#!/bin/sh\nexit 0\n")
        shim.chmod(0o755)
        result = self.run_keeper(target_bytes=b"new")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("mktemp failed creating the state temp file", result.stderr)
        self.assertEqual(self.target.read_bytes(), b"new")
        self.assertFalse(self.state_file.exists())

    def test_empty_mktemp_download_temp_fails_by_name(self):
        """#24181: empty download temp on drift must fail named, closed.

        The shim empties only the first mktemp call (the download temp;
        write_state's later call delegates to the real mktemp). Oracle:
        exit 1 naming the download temp file, error state published,
        target and keeper-prev untouched, and the binary asset is never
        downloaded.
        """
        self.serve_release("fleet-static-test", "2026-12-11T00:00:00Z", b"new")
        previous = Path(str(self.target) + ".keeper-prev")
        previous.write_bytes(b"older backup")
        real_mktemp = shutil.which("mktemp")
        counter = self.tmp / "mktemp-count"
        shim = self.bin_dir / "mktemp"
        shim.write_text(
            "#!/bin/sh\n"
            "count=0\n"
            f'[ -f "{counter}" ] && count=$(cat "{counter}")\n'
            "count=$((count + 1))\n"
            f'printf %s "$count" >"{counter}"\n'
            f'if [ "$count" -eq 1 ]; then exit 0; fi\n'
            f'exec "{real_mktemp}" "$@"\n'
        )
        shim.chmod(0o755)
        result = self.run_keeper(target_bytes=b"running")
        self.assertEqual(result.returncode, 1, result.stderr + result.stdout)
        self.assertIn(
            "mktemp failed creating the download temp file",
            result.stdout + result.stderr + self.keeper_log(),
        )
        self.assertEqual(self.target.read_bytes(), b"running")
        self.assertEqual(previous.read_bytes(), b"older backup")
        self.assertIn("status=error", self.state_file.read_text())
        self.assertNotIn(f"-p {ASSET} --clobber", self.calls())



if __name__ == "__main__":
    unittest.main()
