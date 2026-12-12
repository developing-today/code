"""Regression tests for the Hydra cache-gate payload boundary."""

import json
import os
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

gate = runpy.run_path(str(Path(__file__).with_name("update-nixpkgs-inputs.py")))
parse_latest = gate["parse_latest_finished_eval_id"]
HydraGateError = gate["HydraGateError"]


def payload(eval_id, status=0):
    return {"buildstatus": status, "jobsetevals": [eval_id]}


class ParseLatestFinishedEvalIdTests(unittest.TestCase):
    def test_accepts_positive_int_and_ascii_digit_string(self):
        self.assertEqual(parse_latest(payload(123)), 123)
        self.assertEqual(parse_latest(payload("123")), 123)
        self.assertEqual(parse_latest({"jobsetevals": [7]}), 7)

    def test_refuses_non_positive_or_malformed_eval_ids(self):
        for eval_id in (-5, 0, "0", "-5", " 12", "12\n", 12.0, True, None, [12]):
            with self.subTest(eval_id=eval_id):
                with self.assertRaises(HydraGateError):
                    parse_latest(payload(eval_id))

    def test_refuses_unicode_digit_eval_ids(self):
        # "²".isdigit() is true but int() rejects it raw; Arabic-Indic
        # digits would silently parse. Both must fail closed.
        for eval_id in ("²", "١٢٣"):
            with self.subTest(eval_id=eval_id):
                with self.assertRaisesRegex(HydraGateError, "unexpected jobsetevals"):
                    parse_latest(payload(eval_id))

    def test_refuses_non_int_or_failed_buildstatus(self):
        for status in (False, 0.0, "0", 1, -1):
            with self.subTest(status=status):
                with self.assertRaisesRegex(HydraGateError, "did not succeed"):
                    parse_latest(payload(123, status=status))



class NonHydraBoundaryTests(unittest.TestCase):
    """Missing/corrupt lock, missing nix, and pin-write atomicity."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def write_lock(self, text):
        (self.root / "flake.lock").write_text(text, encoding="utf-8")

    def test_load_flake_lock_fails_closed(self):
        load = gate["load_flake_lock"]
        with self.assertRaises(gate["FlakeLockError"]):
            load(self.root)  # missing
        self.write_lock("{ truncated")
        with self.assertRaises(gate["FlakeLockError"]):
            load(self.root)
        (self.root / "flake.lock").write_bytes(b"\xff\xfe{}")
        with self.assertRaises(gate["FlakeLockError"]):
            load(self.root)
        self.write_lock('{"nodes": {}, "root": "root"}')
        self.assertEqual(load(self.root)["root"], "root")

    def test_missing_nix_binary_is_a_failure_not_a_traceback(self):
        with patch.dict(os.environ, {"PATH": "/nonexistent"}):
            self.assertFalse(gate["update_input"]("nixpkgs", self.root))
            self.assertIsNone(gate["fetch_locked_for_rev"]("a" * 40))

    def test_pin_input_never_truncates_lock_on_dump_failure(self):
        deep = "[" * 3000 + "]" * 3000
        original = (
            '{"nodes": {"root": {"inputs": {"nixpkgs": "nixpkgs"}},'
            ' "nixpkgs": {"locked": {"rev": "' + "a" * 40 + '"},'
            ' "extra": ' + deep + '}}, "root": "root"}'
        )
        self.write_lock(original)
        self.assertFalse(
            gate["pin_input"]("nixpkgs", self.root,
                              {"rev": "b" * 40, "narHash": "sha256-x"})
        )
        self.assertEqual((self.root / "flake.lock").read_text(), original)

    def test_pin_input_rejects_revless_locked_and_pins_valid(self):
        lock = {"nodes": {"root": {"inputs": {"nixpkgs": "nixpkgs"}},
                          "nixpkgs": {"original": {"ref": "nixos-unstable"},
                                      "locked": {"rev": "a" * 40}}},
                "root": "root"}
        self.write_lock(json.dumps(lock))
        self.assertFalse(gate["pin_input"]("nixpkgs", self.root, {"narHash": "x"}))
        self.assertFalse(gate["pin_input"]("nixpkgs", self.root, None))
        self.assertTrue(
            gate["pin_input"]("nixpkgs", self.root,
                              {"rev": "b" * 40, "narHash": "sha256-x"})
        )
        after = json.loads((self.root / "flake.lock").read_text())
        self.assertEqual(after["nodes"]["nixpkgs"]["locked"]["rev"], "b" * 40)
        self.assertEqual(
            after["nodes"]["nixpkgs"]["original"], {"ref": "nixos-unstable"})
        # No temp litter left behind.
        self.assertEqual([p.name for p in self.root.iterdir()], ["flake.lock"])


class DisplayAndDecodeTests(unittest.TestCase):
    def test_format_lines_escape_forged_values(self):
        lines = gate["format_result_lines"]([{
            "url": "u\nRESULT forged", "status": "failed",
            "name": "n\nforged", "old_rev": "r\rforged",
            "new_rev": None, "ref": "x\x1b[31mforged"}])
        for line in lines:
            self.assertNotIn("\n", line)
            self.assertNotIn("\r", line)
            self.assertNotIn("\x1b", line)
        # Ordinary values print unchanged.
        self.assertEqual(gate["_display"]("nixpkgs-master"), "nixpkgs-master")

    def test_non_utf8_nix_output_returns_none(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "nix"
            fake.write_bytes(b"#!/bin/sh\nprintf '\\377\\376'\n")
            fake.chmod(0o755)
            with patch.dict(os.environ, {"PATH": tmp}):
                self.assertIsNone(gate["fetch_locked_for_rev"]("a" * 40))

    def test_hydra_base_url_is_repr_quoted_in_error(self):
        with self.assertRaises(gate["HydraGateError"]) as ctx:
            gate["hydra_cached_revision"]("http://127.0.0.1:9/x\nERROR forged")
        self.assertNotIn("\nERROR", str(ctx.exception))


class LockedEntryTests(unittest.TestCase):
    """Non-scalar/unknown/wrong locked fields must never reach flake.lock."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        lock = {"nodes": {"root": {"inputs": {"nixpkgs": "nixpkgs"}},
                          "nixpkgs": {"locked": {"rev": "a" * 40}}},
                "root": "root"}
        (self.root / "flake.lock").write_text(json.dumps(lock))
        self.original = (self.root / "flake.lock").read_text()

    def valid(self, **over):
        locked = {"lastModified": 1700000000, "narHash": "sha256-x",
                  "owner": "NixOS", "repo": "nixpkgs", "rev": "b" * 40,
                  "type": "github"}
        locked.update(over)
        return locked

    def fetch(self, locked):
        import types
        done = types.SimpleNamespace(
            returncode=0, stdout=json.dumps({"locked": locked}))
        with patch("subprocess.run", return_value=done):
            return gate["fetch_locked_for_rev"]("b" * 40)

    def test_fetch_accepts_complete_valid_locked(self):
        locked = dict(self.valid(), __final=True)
        self.assertEqual(self.fetch(locked), self.valid())

    def test_fetch_and_pin_refuse_bad_locked_fields(self):
        bad = [
            self.valid(lastModified={"evil": 1}),
            self.valid(lastModified=[1700000000]),
            self.valid(lastModified="1700000000"),
            self.valid(lastModified=True),
            self.valid(lastModified=-1),
            self.valid(type=["github"]),
            self.valid(type="tarball"),
            self.valid(owner={"x": 1}),
            self.valid(owner="evil"),
            self.valid(repo=None),
            self.valid(repo="other"),
            self.valid(extra={"deep": [1]}),
            {k: v for k, v in self.valid().items() if k != "lastModified"},
            {k: v for k, v in self.valid().items() if k != "owner"},
        ]
        for locked in bad:
            with self.subTest(locked=locked):
                self.assertIsNone(self.fetch(locked))
                # pin refuses the same shapes (except merely-incomplete
                # ones, covered by the minimal-pin contract) and the
                # lock stays byte-identical either way it refuses.
                if set(locked) == set(self.valid()) or "extra" in locked:
                    self.assertFalse(
                        gate["pin_input"]("nixpkgs", self.root, locked))
                    self.assertEqual(
                        (self.root / "flake.lock").read_text(), self.original)

    def test_pin_accepts_complete_valid_locked(self):
        self.assertTrue(
            gate["pin_input"]("nixpkgs", self.root, self.valid()))
        after = json.loads((self.root / "flake.lock").read_text())
        self.assertEqual(after["nodes"]["nixpkgs"]["locked"], self.valid())


if __name__ == "__main__":
    unittest.main()
