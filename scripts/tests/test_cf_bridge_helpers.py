#!/usr/bin/env python3
"""Contract tests for the cluster-C token bridge: pkgs/cf/cf-authed.py
and pkgs/cf/cf-secret.py (#35124).

Oracle: a stub `cf` executable (written by this test, selected via
$CF_BIN) that records each invocation as JSON lines — argv, the
sha256 of the CLOUDFLARE_API_TOKEN it inherited, and for any @file
argument the file's exact bytes + mode at call time. The helpers pass
iff the recorded invocations match the declared contracts:

- cf-authed: argv passes through verbatim; the stdin token (stripped)
  reaches the child only as CLOUDFLARE_API_TOKEN; the child's exit
  code propagates; empty stdin is a usage error (exit 2) and the stub
  is never invoked.
- cf-secret: the cf argv is exactly `workers secrets update <name>
  --worker <worker> --text @<tmpfile>` (+ `--dry-run` when asked);
  the secret value appears in NO argv element; the @file's bytes are
  the value byte-exactly (no newline added); the temp file is gone
  afterwards; missing/unknown/valueless arguments are usage errors
  (exit 2) and the stub is never invoked.

No network, no real credentials: the token and value are fixtures.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CF_AUTHED = ROOT / "pkgs" / "cf" / "cf-authed.py"
CF_SECRET = ROOT / "pkgs" / "cf" / "cf-secret.py"

STUB = """#!/usr/bin/env python3
import hashlib, json, os, sys
record = {"argv": sys.argv[1:],
          "token_sha256": hashlib.sha256(
              os.environ.get("CLOUDFLARE_API_TOKEN", "").encode()).hexdigest(),
          "files": {}}
for a in sys.argv[1:]:
    if a.startswith("@") and os.path.isfile(a[1:]):
        with open(a[1:], "rb") as f:
            record["files"][a] = {"hex": f.read().hex(),
                                  "mode": oct(os.stat(a[1:]).st_mode & 0o777)}
with open(os.environ["STUB_RECORD"], "a") as f:
    f.write(json.dumps(record) + "\\n")
sys.exit(int(os.environ.get("STUB_CF_EXIT", "0")))
"""

TOKEN = "fixture-token-abc"
VALUE = "fixture-value-without-trailing-newline"


class BridgeTestCase(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="cf-bridge-test-"))
        self.stub = self.tmp / "cf-stub"
        self.stub.write_text(STUB)
        self.stub.chmod(0o755)
        self.record = self.tmp / "record.jsonl"
        self.env = dict(os.environ)
        self.env["CF_BIN"] = str(self.stub)
        self.env["STUB_RECORD"] = str(self.record)

    def run_helper(self, script, args, stdin, extra_env=None):
        env = dict(self.env)
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            [sys.executable, str(script)] + args,
            input=stdin,
            capture_output=True,
            text=True,
            env=env,
            timeout=60,
        )

    def records(self):
        if not self.record.exists():
            return []
        return [json.loads(l) for l in self.record.read_text().splitlines()]

    def token_sha(self):
        return hashlib.sha256(TOKEN.encode()).hexdigest()


class TestCfAuthed(BridgeTestCase):
    def test_passthrough_argv_token_env_and_exit_code(self):
        r = self.run_helper(
            CF_AUTHED,
            ["d1", "query", "db-id", "--sql", "select 1"],
            f"  {TOKEN}\n",
            extra_env={"STUB_CF_EXIT": "7"},
        )
        self.assertEqual(r.returncode, 7)
        (rec,) = self.records()
        self.assertEqual(rec["argv"], ["d1", "query", "db-id", "--sql", "select 1"])
        self.assertEqual(rec["token_sha256"], self.token_sha())

    def test_empty_stdin_is_usage_error_and_never_invokes_cf(self):
        r = self.run_helper(CF_AUTHED, ["auth", "whoami"], "  \n")
        self.assertEqual(r.returncode, 2)
        self.assertEqual(self.records(), [])


class TestCfSecret(BridgeTestCase):
    def payload(self, value=VALUE):
        return json.dumps({"token": TOKEN, "name": "MY_SECRET", "value": value})

    def test_exact_invocation_and_byte_exact_value_file(self):
        r = self.run_helper(CF_SECRET, ["--worker", "my-worker"], self.payload())
        self.assertEqual(r.returncode, 0, r.stderr)
        (rec,) = self.records()
        argv = rec["argv"]
        self.assertEqual(
            argv[:7],
            [
                "workers",
                "secrets",
                "update",
                "MY_SECRET",
                "--worker",
                "my-worker",
                "--text",
            ],
        )
        self.assertTrue(argv[7].startswith("@"))
        self.assertNotIn(VALUE, " ".join(argv))
        entry = rec["files"][argv[7]]
        self.assertEqual(bytes.fromhex(entry["hex"]), VALUE.encode())
        self.assertEqual(entry["mode"], "0o600")
        self.assertFalse(Path(argv[7][1:]).exists(), "temp value file must be removed")
        self.assertEqual(rec["token_sha256"], self.token_sha())

    def test_value_with_embedded_newline_stays_byte_exact(self):
        value = "line1\nline2"
        r = self.run_helper(CF_SECRET, ["--worker=w2"], self.payload(value))
        self.assertEqual(r.returncode, 0, r.stderr)
        (rec,) = self.records()
        entry = rec["files"][rec["argv"][7]]
        self.assertEqual(bytes.fromhex(entry["hex"]), value.encode())

    def test_dry_run_is_forwarded(self):
        r = self.run_helper(CF_SECRET, ["--worker", "w", "--dry-run"], self.payload())
        self.assertEqual(r.returncode, 0, r.stderr)
        (rec,) = self.records()
        self.assertEqual(rec["argv"][-1], "--dry-run")

    def test_usage_errors_never_invoke_cf(self):
        for args in ([], ["--worker"], ["--worker="], ["--bogus"], ["extra"]):
            r = self.run_helper(CF_SECRET, args, self.payload())
            self.assertEqual(r.returncode, 2, f"args={args}")
        self.assertEqual(self.records(), [])

    def test_bad_stdin_is_an_error_and_never_invokes_cf(self):
        r = self.run_helper(CF_SECRET, ["--worker", "w"], "not json")
        self.assertEqual(r.returncode, 2)
        self.assertEqual(self.records(), [])


if __name__ == "__main__":
    unittest.main()
