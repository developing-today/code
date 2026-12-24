"""Tests for check-16kb-alignment.py (#29451).

Run with: python3 -m unittest discover -s pkgs/id/android/tests
"""

from __future__ import annotations

import importlib.util
import io
import struct
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-16kb-alignment.py"
_spec = importlib.util.spec_from_file_location("check_16kb_alignment", SCRIPT)
assert _spec is not None and _spec.loader is not None
checker = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = checker
_spec.loader.exec_module(checker)

PT_LOAD = 1
PT_DYNAMIC = 2
PT_GNU_RELRO = 0x6474E552
LIB = "lib/arm64-v8a/libid_android_remote.so"


def elf64(segments: list[tuple[int, int]], big_endian: bool = False) -> bytes:
    """A minimal ELF64 image with the given (p_type, p_align) segments."""
    end = ">" if big_endian else "<"
    header = bytearray(64)
    header[:4] = b"\x7fELF"
    header[4] = 2
    header[5] = 2 if big_endian else 1
    header[6] = 1
    struct.pack_into(end + "HH", header, 0x10, 3, 183)
    struct.pack_into(end + "Q", header, 0x20, 64)
    struct.pack_into(end + "HHH", header, 0x34, 64, 56, len(segments))
    body = b"".join(
        struct.pack(end + "IIQQQQQQ", kind, 4, 0, 0, 0, 0, 0, align)
        for kind, align in segments
    )
    return bytes(header) + body


def elf32(segments: list[tuple[int, int]]) -> bytes:
    """A minimal little-endian ELF32 image."""
    header = bytearray(52)
    header[:4] = b"\x7fELF"
    header[4] = 1
    header[5] = 1
    header[6] = 1
    struct.pack_into("<HH", header, 0x10, 3, 40)
    struct.pack_into("<I", header, 0x1C, 52)
    struct.pack_into("<HHH", header, 0x28, 52, 32, len(segments))
    body = b"".join(
        struct.pack("<IIIIIIII", kind, 0, 0, 0, 0, 0, 4, align)
        for kind, align in segments
    )
    return bytes(header) + body


GOOD = [(PT_LOAD, 0x4000), (PT_LOAD, 0x4000), (PT_DYNAMIC, 8), (PT_GNU_RELRO, 1)]
FOUR_K = [(PT_LOAD, 0x1000), (PT_LOAD, 0x4000), (PT_GNU_RELRO, 1)]


def apk(path: Path, library: bytes, stored: bool, aligned: bool) -> Path:
    """Write an APK holding one native library, stored or deflated."""
    info = zipfile.ZipInfo(LIB)
    info.compress_type = zipfile.ZIP_STORED if stored else zipfile.ZIP_DEFLATED
    if stored and aligned:
        # zipalign pads with its own extra field (tag 0xD935) to put the data
        # on a 16 KB boundary; do the same for the first entry at offset 0.
        pad = 0x4000 - 30 - len(LIB) - 4
        info.extra = struct.pack("<HH", 0xD935, pad) + bytes(pad)
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(info, library)
        archive.writestr("AndroidManifest.xml", b"<manifest/>")
    return path


def run_main(args: list[str]) -> tuple[int, str]:
    out, err = io.StringIO(), io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        code = checker.main(args)
    return code, out.getvalue() + err.getvalue()


class ElfTests(unittest.TestCase):
    def test_sixteen_kb_library_passes(self) -> None:
        self.assertEqual(checker.elf_problems(elf64(GOOD)), [])
        self.assertEqual(checker.elf_problems(elf64(GOOD, big_endian=True)), [])
        self.assertEqual(checker.elf_problems(elf32(GOOD)), [])

    def test_four_kb_load_segment_fails(self) -> None:
        problems = checker.elf_problems(elf64(FOUR_K))
        self.assertEqual(
            problems, ["LOAD segment 0 aligned to 0x1000, needs >= 0x4000"]
        )
        self.assertEqual(len(checker.elf_problems(elf32(FOUR_K))), 1)

    def test_larger_alignment_is_fine(self) -> None:
        self.assertEqual(
            checker.elf_problems(elf64([(PT_LOAD, 0x10000), (PT_GNU_RELRO, 1)])), []
        )

    def test_missing_relro_and_loads_are_reported(self) -> None:
        self.assertEqual(
            checker.elf_problems(elf64([(PT_LOAD, 0x4000)])), ["no GNU_RELRO segment"]
        )
        self.assertEqual(
            checker.elf_problems(elf64([(PT_DYNAMIC, 8)])),
            ["no LOAD segments", "no GNU_RELRO segment"],
        )

    def test_malformed_input_is_refused_not_crashing(self) -> None:
        self.assertEqual(checker.elf_problems(b"not elf at all"), ["not an ELF file"])
        self.assertEqual(
            checker.elf_problems(elf64(GOOD)[:70]),
            ["program headers run past the end of the file"],
        )
        self.assertEqual(checker.elf_problems(elf64([])), ["no program headers"])
        broken = bytearray(elf64(GOOD))
        broken[4] = 9
        self.assertEqual(
            checker.elf_problems(bytes(broken)), ["unknown ELF class or byte order"]
        )


class ApkTests(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())

    def test_aligned_stored_library_passes(self) -> None:
        path = apk(self.dir / "good.apk", elf64(GOOD), stored=True, aligned=True)
        reports = checker.check_apk(path)
        self.assertEqual([r.name for r in reports], [f"good.apk!{LIB}"])
        self.assertTrue(reports[0].ok, reports[0].problems)

    def test_misaligned_stored_library_fails(self) -> None:
        path = apk(self.dir / "bad.apk", elf64(GOOD), stored=True, aligned=False)
        (report,) = checker.check_apk(path)
        self.assertEqual(len(report.problems), 1)
        self.assertIn("not on a 16 KB boundary", report.problems[0])

    def test_compressed_library_needs_only_elf_alignment(self) -> None:
        path = apk(self.dir / "deflated.apk", elf64(GOOD), stored=False, aligned=False)
        (report,) = checker.check_apk(path)
        self.assertTrue(report.ok, report.problems)
        path = apk(
            self.dir / "deflated4k.apk", elf64(FOUR_K), stored=False, aligned=False
        )
        (report,) = checker.check_apk(path)
        self.assertFalse(report.ok)


class MainTests(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())

    def test_directory_of_good_libraries_exits_zero(self) -> None:
        (self.dir / "arm64-v8a").mkdir()
        (self.dir / "arm64-v8a" / "libgood.so").write_bytes(elf64(GOOD))
        (self.dir / "notes.txt").write_text("ignored")
        code, output = run_main([str(self.dir)])
        self.assertEqual(code, 0, output)
        self.assertIn("1/1 libraries 16 KB-ready", output)

    def test_any_failure_exits_one(self) -> None:
        (self.dir / "libgood.so").write_bytes(elf64(GOOD))
        (self.dir / "libbad.so").write_bytes(elf64(FOUR_K))
        code, output = run_main([str(self.dir)])
        self.assertEqual(code, 1)
        self.assertIn("FAIL", output)
        self.assertIn("1/2 libraries 16 KB-ready", output)

    def test_no_libraries_is_a_failure(self) -> None:
        empty = apk(self.dir / "empty.apk", elf64(GOOD), stored=False, aligned=False)
        with zipfile.ZipFile(empty, "w") as archive:
            archive.writestr("classes.dex", b"dex")
        code, output = run_main([str(empty)])
        self.assertEqual(code, 1)
        self.assertIn("no native libraries", output)

    def test_usage_errors_exit_two(self) -> None:
        self.assertEqual(run_main([])[0], 2)
        self.assertEqual(run_main([str(self.dir / "missing.apk")])[0], 2)


if __name__ == "__main__":
    unittest.main()
