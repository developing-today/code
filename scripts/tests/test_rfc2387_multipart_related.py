"""RFC 2387 multipart/related tests (#27484). Oracle: RFC 2387 sec. 3."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc2387_multipart_related.py"
spec = importlib.util.spec_from_file_location("rfc2387", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod  # dataclass resolution needs registration
spec.loader.exec_module(mod)

PARTS = [
    mod.RelatedPart("image/png", "<img1@example>", b"png"),
    mod.RelatedPart("text/html; charset=utf-8", "<root@example>", b"<html>"),
    mod.RelatedPart("text/css", "style@example", b"css"),
]


class MultipartRelatedTest(unittest.TestCase):
    def test_type_parameter_mandatory(self):
        with self.assertRaises(mod.MissingTypeParameter):
            mod.resolve_root('multipart/related; boundary="x"', PARTS)

    def test_default_root_is_first_part(self):
        root = mod.resolve_root(
            'multipart/related; boundary="x"; type="image/png"', PARTS
        )
        self.assertIs(root, PARTS[0])

    def test_start_content_id_root_resolution(self):
        root = mod.resolve_root(
            'multipart/related; boundary="x"; type="text/html"; start="<root@example>"',
            PARTS,
        )
        self.assertIs(root, PARTS[1])
        # start without angle brackets resolves the same part.
        root = mod.resolve_root(
            'multipart/related; type="text/html"; start="root@example"', PARTS
        )
        self.assertIs(root, PARTS[1])
        with self.assertRaises(mod.RootNotFound):
            mod.resolve_root(
                'multipart/related; type="text/html"; start="<missing@example>"', PARTS
            )

    def test_type_must_match_root(self):
        with self.assertRaises(mod.RootTypeMismatch):
            mod.resolve_root(
                'multipart/related; type="text/html"', PARTS
            )  # root is png
        with self.assertRaises(mod.RootTypeMismatch):
            mod.resolve_root(
                'multipart/related; type="image/png"; start="<root@example>"', PARTS
            )
        # Case and parameters on the root type do not break the match.
        root = mod.resolve_root(
            'multipart/related; type="TEXT/HTML"; start="<root@example>"', PARTS
        )
        self.assertIs(root, PARTS[1])

    def test_cid_angle_bracket_normalization(self):
        for reference in (
            "cid:img1@example",
            "cid:<img1@example>",
            "<img1@example>",
            "img1@example",
            "cid:img1%40example",
        ):
            with self.subTest(reference=reference):
                self.assertIs(mod.resolve_cid(reference, PARTS), PARTS[0])
        self.assertIs(mod.resolve_cid("cid:<style@example>", PARTS), PARTS[2])
        with self.assertRaises(mod.RootNotFound):
            mod.resolve_cid("cid:nope@example", PARTS)


if __name__ == "__main__":
    unittest.main()
