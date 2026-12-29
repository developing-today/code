"""Cursor::new overwrite-risk audit tests (#25874)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_cursor_audit.py"
spec = importlib.util.spec_from_file_location("rust_cursor_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class RustCursorAuditTest(unittest.TestCase):
    def test_empty_buffers_are_fine(self):
        for arg in ("Vec::new()", "vec![]", "Vec::with_capacity(64)", 'b""'):
            self.assertEqual(mod.classify_argument(arg), "empty", arg)

    def test_reference_cursor_is_read_only(self):
        self.assertEqual(mod.classify_argument("&bytes"), "reference")
        self.assertEqual(mod.classify_argument("&buf[..]"), "reference")

    def test_zero_filled_buffer_is_intentional_overwrite(self):
        self.assertEqual(mod.classify_argument("vec![0u8; 4096]"), "zero-filled")

    def test_existing_buffer_is_candidate(self):
        src = "let mut c = Cursor::new(buf);\nc.write_all(&data)?;\n"
        result = mod.scan_source(src, "x.rs")
        self.assertEqual(result["counts"]["candidate"], 1)
        self.assertEqual(result["candidates"][0]["line"], 1)

    def test_seek_to_end_clears_candidate(self):
        src = (
            "let mut c = Cursor::new(buf);\n"
            "c.seek(SeekFrom::End(0))?;\n"
            "c.write_all(&data)?;\n"
        )
        result = mod.scan_source(src)
        self.assertEqual(result["counts"]["candidate"], 0)
        self.assertEqual(result["counts"]["seek-to-end"], 1)

    def test_set_position_len_clears_candidate(self):
        src = (
            "let mut c = Cursor::new(existing);\n"
            "c.set_position(c.get_ref().len() as u64);\n"
        )
        self.assertEqual(mod.scan_source(src)["counts"]["candidate"], 0)

    def test_nested_call_argument_extracted(self):
        src = "let c = Cursor::new(serialize(&value)?);\n"
        result = mod.scan_source(src)
        self.assertEqual(result["counts"]["candidate"], 1)
        self.assertIn("serialize", result["candidates"][0]["argument"])

    def test_mixed_counts(self):
        src = (
            "let a = Cursor::new(Vec::new());\n"
            "let b = Cursor::new(&data);\n"
            "let c = Cursor::new(vec![0; 8]);\n"
            "let d = Cursor::new(payload.to_vec());\n"
        )
        counts = mod.scan_source(src)["counts"]
        self.assertEqual(counts["empty"], 1)
        self.assertEqual(counts["reference"], 1)
        self.assertEqual(counts["zero-filled"], 1)
        self.assertEqual(counts["candidate"], 1)


if __name__ == "__main__":
    unittest.main()
