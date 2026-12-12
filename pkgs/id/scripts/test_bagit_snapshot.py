"""Independent manifest checks for the ID snapshot BagIt wrapper (#22177)."""

import hashlib
from pathlib import Path
import tempfile
import unittest

from bagit_snapshot import write_bag


REFERENCE = (
    Path(__file__).resolve().parents[3] / "doc"
    / "2026-11-25T01-29-01Z_design_id-apps_d4_sneakernet-bundles" / "example.idbundle"
)


def verify_payload(bag: Path) -> bool:
    for algorithm in ("sha256", "sha512"):
        checksum, relative = (bag / f"manifest-{algorithm}.txt").read_text("ascii").split()
        if relative != "data/snapshot" or not (bag / relative).is_file():
            return False
        if hashlib.new(algorithm, (bag / relative).read_bytes()).hexdigest() != checksum:
            return False
    return True


class SnapshotBagTest(unittest.TestCase):
    def test_reference_snapshot_preserves_identity_and_detects_damage(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "permitted snapshot.idbundle"
            source.write_bytes(REFERENCE.read_bytes())
            (root / "private-neighbor").write_bytes(b"excluded")
            bag = root / "export"
            write_bag(source, bag)
            self.assertEqual((bag / "bagit.txt").read_bytes(), (
                b"BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n"
            ))
            self.assertEqual([p.name for p in (bag / "data").iterdir()], ["snapshot"])
            payload = bag / "data/snapshot"
            self.assertEqual(payload.read_bytes(), REFERENCE.read_bytes())
            self.assertTrue(verify_payload(bag))
            payload.write_bytes(payload.read_bytes()[:-1])
            self.assertFalse(verify_payload(bag))
            payload.unlink()
            self.assertFalse(verify_payload(bag))

    def test_multichunk_payload_and_existing_destination(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "snapshot"
            source.write_bytes(b"z" * (1024 * 1024 + 17))
            bag = root / "bag"
            write_bag(source, bag)
            source.write_bytes(b"second export")
            with self.assertRaises(FileExistsError):
                write_bag(source, bag)
            self.assertTrue(verify_payload(bag))
            self.assertEqual((bag / "data/snapshot").stat().st_size, 1024 * 1024 + 17)

    def test_string_paths_work_and_malformed_paths_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "snapshot"
            source.write_bytes(b"payload")
            write_bag(str(source), str(root / "bag"))
            self.assertTrue(verify_payload(root / "bag"))
            for snapshot, destination in ((123, root / "x"), (source, 123),
                                          (source, ""), ("", root / "x"),
                                          (source, b"bytes")):
                with self.assertRaises(ValueError):
                    write_bag(snapshot, destination)
            self.assertFalse((root / "x").exists())

    def test_surrogate_paths_fail_closed_before_output_creation(self):
        # Boundary (#23541): lone-surrogate paths raise the module
        # ValueError, never leak UnicodeEncodeError from mkdir/open.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "snapshot"
            source.write_bytes(b"payload")
            with self.assertRaisesRegex(ValueError, "expected a non-empty destination path"):
                write_bag(source, "bad\ud800bag")
            with self.assertRaisesRegex(ValueError, "expected a non-empty snapshot path"):
                write_bag("bad\ud800snap", root / "bag")
            self.assertFalse((root / "bag").exists())

    def test_directory_input_is_rejected_before_output_creation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaises(ValueError):
                write_bag(root, root / "bag")
            self.assertFalse((root / "bag").exists())


if __name__ == "__main__":
    unittest.main()
