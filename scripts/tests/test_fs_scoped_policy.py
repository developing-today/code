import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import fs_scoped_policy as fs  # noqa: E402


class FsScopedPolicyTest(unittest.TestCase):
    def test_path_normalisation_inside_scope(self):
        self.assertEqual(fs.normalise_scoped_path("a/b/c.txt"), "a/b/c.txt")
        self.assertEqual(fs.normalise_scoped_path("a/c/../b"), "a/b")

    def test_path_escapes_refused_by_name(self):
        for bad in (
            "/etc/passwd",
            "../x",
            "a/../../x",
            "~/x",
            "a\\b",
            "a//b",
            "",
            "a/./b",
            "a\x00b",
        ):
            with self.assertRaises(fs.ScopedFsRefusal, msg=bad):
                fs.normalise_scoped_path(bad)

    def test_scope_postures(self):
        export = fs.ScopedGrant("operator_export")
        self.assertEqual(export.admit("out.bin", write=True), "out.bin")
        with self.assertRaises(fs.ScopedFsRefusal):
            export.admit("out.bin", write=False)
        with self.assertRaises(fs.ScopedFsRefusal):
            fs.ScopedGrant("nope")

    def test_quota_accounting(self):
        grant = fs.ScopedGrant("world_shared", quota_bytes=100)
        grant.admit("a", write=True, size=60)
        with self.assertRaises(fs.ScopedFsRefusal):
            grant.admit("b", write=True, size=41)
        grant.admit("b", write=True, size=40)
        self.assertEqual(grant.used_bytes, 100)

    def test_host_explicit_grant_validation(self):
        ok = fs.validate_host_explicit_grant(
            {"path": "/srv/exports", "purpose": "nightly export", "expires_at": 2000},
            now=1000,
        )
        self.assertFalse(ok["broad"])
        self.assertFalse(ok["write"])

    def test_host_explicit_refusals(self):
        base = {"path": "/srv/exports", "purpose": "x", "expires_at": 2000}
        for patch in (
            {"path": "relative"},
            {"path": "/srv/../etc"},
            {"purpose": " "},
            {"expires_at": 999},
            {"path": "/"},
            {"path": "/home"},
        ):
            with self.assertRaises(fs.ScopedFsRefusal, msg=str(patch)):
                fs.validate_host_explicit_grant({**base, **patch}, now=1000)
        broad = fs.validate_host_explicit_grant(
            {**base, "path": "/home", "broad_ack": True}, now=1000
        )
        self.assertTrue(broad["broad"])

    def test_compound_disclosure_grading(self):
        private = fs.ScopedGrant("app_private")
        shared = fs.ScopedGrant("world_shared")
        export = fs.ScopedGrant("operator_export")
        self.assertEqual(fs.compound_disclosure([private], [])["level"], "none")
        self.assertEqual(
            fs.compound_disclosure([export], ["a.example"])["level"], "none"
        )
        self.assertEqual(
            fs.compound_disclosure([shared], ["a.example"])["level"], "advisory"
        )
        self.assertEqual(
            fs.compound_disclosure([private], ["a.example"])["level"], "elevated"
        )
        self.assertEqual(
            fs.compound_disclosure([shared], ["*.example"])["level"], "elevated"
        )


if __name__ == "__main__":
    unittest.main()
