import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import asset_slot_contract as asc  # noqa: E402

SPEC = {
    "name": "hero",
    "scope": "opt-in-peers",
    "formats": ["png", "webp"],
    "max_bytes": 1000,
    "max_width": 512,
    "max_height": 512,
    "grid": 8,
    "alpha_coverage": [0.0, 0.5],
    "min_contrast": 4.5,
}
ASSET = {
    "format": "png",
    "bytes": 500,
    "width": 256,
    "height": 128,
    "alpha_coverage": 0.25,
    "foreground": "#000000",
    "background": "#ffffff",
    "digest": "sha256:abc",
}


class AssetSlotContractTest(unittest.TestCase):
    def test_valid_asset_passes(self):
        self.assertEqual(asc.validate_asset(SPEC, ASSET), [])

    def test_contrast_ratio_extremes(self):
        self.assertAlmostEqual(asc.contrast_ratio("#000000", "#ffffff"), 21.0, places=5)
        self.assertAlmostEqual(asc.contrast_ratio("#123456", "#123456"), 1.0)
        with self.assertRaises(ValueError):
            asc.contrast_ratio("black", "#ffffff")

    def test_contract_violations_named(self):
        bad = dict(
            ASSET,
            format="gif",
            bytes=2000,
            width=250,
            alpha_coverage=0.9,
            foreground="#777777",
            background="#888888",
        )
        findings = asc.validate_asset(SPEC, bad)
        joined = " ".join(findings)
        for needle in ("format", "bytes", "grid", "alpha", "contrast"):
            self.assertIn(needle, joined)

    def test_malformed_spec_rejected(self):
        self.assertTrue(asc.validate_spec(dict(SPEC, name="Hero!")))
        self.assertTrue(asc.validate_spec(dict(SPEC, scope="everyone")))
        self.assertTrue(asc.validate_spec(dict(SPEC, formats=[])))
        self.assertTrue(asc.validate_spec(dict(SPEC, alpha_coverage=[0.8, 0.2])))

    def test_visibility_scopes(self):
        self.assertTrue(asc.visible_to("local-only", "local"))
        self.assertFalse(asc.visible_to("local-only", "peer", opted_in=True))
        self.assertFalse(asc.visible_to("local-only", "world"))
        self.assertTrue(asc.visible_to("opt-in-peers", "peer", opted_in=True))
        self.assertFalse(asc.visible_to("opt-in-peers", "peer"))
        self.assertFalse(asc.visible_to("opt-in-peers", "world", opted_in=True))
        self.assertTrue(asc.visible_to("world-broadcast", "world"))
        self.assertTrue(asc.visible_to("world-broadcast", "peer"))

    def test_handle_opaque_and_deterministic(self):
        handle = asc.issue_handle(SPEC, ASSET, "peer", opted_in=True)
        self.assertTrue(handle.startswith("slot:"))
        self.assertEqual(handle, asc.issue_handle(SPEC, ASSET, "peer", opted_in=True))
        self.assertNotIn("sha256:abc", handle)

    def test_handle_refused_on_violation_or_scope(self):
        self.assertIsNone(
            asc.issue_handle(SPEC, dict(ASSET, bytes=99999), "peer", opted_in=True)
        )
        self.assertIsNone(asc.issue_handle(SPEC, ASSET, "world"))
        self.assertIsNone(asc.issue_handle(SPEC, ASSET, "peer"))


if __name__ == "__main__":
    unittest.main()
