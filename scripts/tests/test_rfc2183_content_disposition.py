"""RFC 2183 Content-Disposition tests (#27464). Oracle: RFC 2183."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc2183_content_disposition.py"
spec = importlib.util.spec_from_file_location("rfc2183", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod  # dataclass resolution needs registration
spec.loader.exec_module(mod)


class ContentDispositionTest(unittest.TestCase):
    def test_unknown_type_falls_back_to_attachment(self):
        parsed = mod.parse('x-custom-thing; filename="a.txt"')
        self.assertEqual(parsed.raw_type, "x-custom-thing")
        self.assertEqual(parsed.effective_type, "attachment")
        self.assertEqual(mod.parse(None).effective_type, "attachment")
        self.assertEqual(mod.parse("").effective_type, "attachment")
        self.assertEqual(mod.parse("inline").effective_type, "inline")
        self.assertEqual(mod.parse("ATTACHMENT").effective_type, "attachment")

    def test_date_and_size_parameters(self):
        parsed = mod.parse(
            'attachment; filename="a.txt"; size=1234; '
            'creation-date="Wed, 24 Dec 2026 12:00:00 +0000"; '
            'modification-date="Thu, 25 Dec 2026 12:00:00 +0000"; '
            'read-date="Fri, 26 Dec 2026 12:00:00 +0000"'
        )
        self.assertEqual(parsed.size, 1234)
        self.assertEqual(parsed.date("creation-date").day, 24)
        self.assertEqual(parsed.date("modification-date").day, 25)
        self.assertEqual(parsed.date("read-date").day, 26)
        self.assertIsNone(mod.parse("attachment").size)
        self.assertIsNone(mod.parse("attachment").date("creation-date"))
        with self.assertRaises(ValueError):
            mod.parse("attachment; size=-5").size
        with self.assertRaises(ValueError):
            mod.parse("attachment; size=lots").size

    def test_filename_traversal_sanitization(self):
        cases = {
            "../../etc/passwd": "passwd",
            "..\\..\\windows\\system32\\evil.exe": "evil.exe",
            "/absolute/path/file.txt": "file.txt",
            "C:\\Users\\x\\file.txt": "file.txt",
            "..": "download",
            ".": "download",
            "": "download",
            "normal name.pdf": "normal name.pdf",
            "evil\x00name.txt": "evilname.txt",
        }
        for raw, expected in cases.items():
            with self.subTest(raw=raw):
                self.assertEqual(mod.sanitize_filename(raw), expected)
                self.assertNotIn("/", mod.sanitize_filename(raw))
                self.assertNotIn("\\", mod.sanitize_filename(raw))
        parsed = mod.parse('attachment; filename="../../etc/shadow"')
        self.assertEqual(parsed.safe_filename, "shadow")

    def test_multipart_nesting_walk(self):
        inner = mod.Part(mod.parse('attachment; filename="inner.txt"'))
        sibling = mod.Part(mod.parse("inline"))
        outer = mod.Part(
            mod.parse("attachment"),
            children=[mod.Part(mod.parse("inline"), children=[inner]), sibling],
        )
        walked = [part.disposition.effective_type for part in outer.walk()]
        self.assertEqual(walked, ["attachment", "inline", "attachment", "inline"])
        filenames = [
            p.disposition.safe_filename for p in outer.walk() if p.disposition.filename
        ]
        self.assertEqual(filenames, ["inner.txt"])


if __name__ == "__main__":
    unittest.main()
