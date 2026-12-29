"""RFC 2231/8187 filename parameter tests (#27430)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc2231_8187_params.py"
spec = importlib.util.spec_from_file_location("rfc2231_8187_params", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class ParamsTest(unittest.TestCase):
    def test_http_filename_star_utf8(self):
        header = "attachment; filename*=UTF-8''%e2%82%ac%20rates.pdf"
        self.assertEqual(mod.parse_http_filename(header), "€ rates.pdf")

    def test_http_filename_star_wins_and_encode_roundtrip(self):
        encoded = mod.encode_rfc8187("€ rates.pdf")
        header = f'attachment; filename="fallback.pdf"; filename*={encoded}'
        self.assertEqual(mod.parse_http_filename(header), "€ rates.pdf")

    def test_http_continuations_forbidden(self):
        with self.assertRaises(ValueError):
            mod.parse_http_filename(
                "attachment; filename*0*=UTF-8''%e2%82%ac; filename*1=.pdf"
            )
        with self.assertRaises(ValueError):
            mod.parse_http_filename("attachment; filename*0=a; filename*1=b")

    def test_http_ext_value_validation(self):
        for bad in (
            "filename*=UTF-8''%zz",
            "filename*=%e2%82%ac",
            "filename*=UTF-8''has space.pdf",
            "filename*=no-such-charset''abc",
        ):
            with self.assertRaises(ValueError, msg=bad):
                mod.parse_http_filename(f"attachment; {bad}")

    def test_mime_continuations_assemble(self):
        header = "attachment; filename*0*=UTF-8''%e2%82%ac%20ra; filename*1=tes.pdf"
        self.assertEqual(mod.parse_mime_filename(header), "€ rates.pdf")

    def test_mime_charset_prefix_only_first_segment(self):
        with self.assertRaises(ValueError):
            mod.parse_mime_filename(
                "attachment; filename*0=abc; filename*1*=UTF-8''def"
            )
        with self.assertRaises(ValueError):  # encoded first, no prefix
            mod.parse_mime_filename(
                "attachment; filename*0*=%e2%82%ac; filename*1=.pdf"
            )

    def test_mime_gaps_and_mixing_rejected(self):
        with self.assertRaises(ValueError):
            mod.parse_mime_filename("attachment; filename*0=a; filename*2=c")
        with self.assertRaises(ValueError):
            mod.parse_mime_filename(
                "attachment; filename=a.pdf; filename*0=b; filename*1=c"
            )


if __name__ == "__main__":
    unittest.main()
