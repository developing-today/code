"""Unit tests for verify-explorer-release-pair.py (#3352)."""

from contextlib import redirect_stderr, redirect_stdout
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest

SCRIPT_PATH = Path(__file__).resolve().parent / "verify-explorer-release-pair.py"
SPEC = importlib.util.spec_from_file_location("verify_explorer_release_pair", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)

SHA = "a" * 40
OTHER_SHA = "b" * 40
IMG_DIGEST = "sha256:" + ("1" * 64)
OTHER_IMG_DIGEST = "sha256:" + ("2" * 64)
CAT_DIGEST = "sha256:" + ("3" * 64)
OTHER_CAT_DIGEST = "sha256:" + ("4" * 64)


def valid_observed(alias=None):
    data = {
        "worker_revision": SHA,
        "image_revision": SHA,
        "image_ref": f"ghcr.io/developing-today/id@{IMG_DIGEST}",
        "catalog_revision": SHA,
        "catalog_digest": CAT_DIGEST,
    }
    if alias is not None:
        data["mutable_alias_digest"] = alias
    return data


class VerifyExplorerReleasePairTests(unittest.TestCase):
    def test_exact_match_without_alias(self):
        report = MOD.inspect(SHA, IMG_DIGEST, CAT_DIGEST, valid_observed())
        self.assertTrue(report["match"])
        self.assertIsNone(report["alias_matches_pinned_image"])
        self.assertEqual(report["scope"], "supplied_readback_only")

    def test_alias_diagnostic_does_not_mask_match_or_mismatch(self):
        same = MOD.inspect(SHA, IMG_DIGEST, CAT_DIGEST, valid_observed(alias=IMG_DIGEST))
        self.assertTrue(same["match"])
        self.assertTrue(same["alias_matches_pinned_image"])

        drifted = MOD.inspect(SHA, IMG_DIGEST, CAT_DIGEST, valid_observed(alias=OTHER_IMG_DIGEST))
        self.assertTrue(drifted["match"])
        self.assertFalse(drifted["alias_matches_pinned_image"])

    def test_revision_and_digest_mismatches_fail_match(self):
        bad = valid_observed()
        bad["worker_revision"] = OTHER_SHA
        bad["catalog_digest"] = OTHER_CAT_DIGEST
        report = MOD.inspect(SHA, IMG_DIGEST, CAT_DIGEST, bad)
        self.assertFalse(report["match"])
        self.assertFalse(report["checks"]["worker_revision"])
        self.assertFalse(report["checks"]["catalog_digest"])
        self.assertTrue(report["checks"]["image_digest"])

    def test_rejects_duplicate_and_unknown_fields(self):
        with self.assertRaises(ValueError):
            MOD.unique_fields([("worker_revision", SHA), ("worker_revision", SHA)])
        extra = valid_observed()
        extra["unexpected"] = "value"
        with self.assertRaises(ValueError):
            MOD.inspect(SHA, IMG_DIGEST, CAT_DIGEST, extra)

    def test_cli_accepts_valid_file_and_exits_1_on_mismatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "readback.json"
            p.write_text(json.dumps(valid_observed()), encoding="utf-8")
            out = io.StringIO()
            with redirect_stdout(out):
                MOD.main([SHA, IMG_DIGEST, CAT_DIGEST, str(p)])
            parsed = json.loads(out.getvalue())
            self.assertTrue(parsed["match"])

            out_bad = io.StringIO()
            with redirect_stdout(out_bad), self.assertRaises(SystemExit) as ctx:
                MOD.main([OTHER_SHA, IMG_DIGEST, CAT_DIGEST, str(p)])
            self.assertEqual(ctx.exception.code, 1)
            self.assertFalse(json.loads(out_bad.getvalue())["match"])

    def test_cli_rejects_symlink_oversized_and_empty_path_with_status_2(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "target.json"
            target.write_text(json.dumps(valid_observed()), encoding="utf-8")
            link = Path(tmp) / "link.json"
            link.symlink_to(target)
            with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ctx:
                MOD.main([SHA, IMG_DIGEST, CAT_DIGEST, str(link)])
            self.assertEqual(ctx.exception.code, 2)

            big = Path(tmp) / "big.json"
            big.write_bytes(b" " * (MOD.MAX_BYTES + 1))
            with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ctx:
                MOD.main([SHA, IMG_DIGEST, CAT_DIGEST, str(big)])
            self.assertEqual(ctx.exception.code, 2)

            with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ctx:
                MOD.main([SHA, IMG_DIGEST, CAT_DIGEST, "   "])
            self.assertEqual(ctx.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
