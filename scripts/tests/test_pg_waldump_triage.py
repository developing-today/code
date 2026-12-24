import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_waldump_triage import (
    archive_plan, build_command, is_saved_image_name, saved_image_name,
    validate_archive_members,
)


class PgWaldumpTriageTest(unittest.TestCase):
    def test_relation_block_fork_command(self):
        argv = build_command(path="/pg_wal", relation="1663/16384/16400",
                             block=42, fork="main",
                             startseg="0000000100000000000000A1")
        self.assertEqual(
            ["pg_waldump", "--path=/pg_wal", "-R", "1663/16384/16400",
             "-B", "42", "-F", "main", "0000000100000000000000A1"], argv)

    def test_block_requires_relation_and_fork_validated(self):
        with self.assertRaises(ValueError):
            build_command(block=1)
        with self.assertRaises(ValueError):
            build_command(relation="16400")
        with self.assertRaises(ValueError):
            build_command(relation="1/2/3", fork="toast")

    def test_fullpage_stats_quiet_save(self):
        argv = build_command(fullpage_only=True, stats="record", quiet=True,
                             save_fullpage="/tmp/triage/images", limit=10)
        self.assertEqual(
            ["pg_waldump", "-w", "--stats=record", "-q",
             "--save-fullpage=/tmp/triage/images", "-n", "10"], argv)
        self.assertIn("-z", build_command(stats=True))
        with self.assertRaises(ValueError):
            build_command(stats="page")

    def test_segment_validation(self):
        with self.assertRaises(ValueError):
            build_command(startseg="XYZ")
        with self.assertRaises(ValueError):
            build_command(endseg="0000000100000000000000A1")

    def test_saved_image_filename_round_trip(self):
        name = saved_image_name(1, 0, 0xA1B2C3, 1663, 16384, 16400, 42, "fsm")
        self.assertEqual("00000001-00000000-00A1B2C3.1663.16384.16400.42_fsm",
                         name)
        self.assertTrue(is_saved_image_name(name))
        self.assertFalse(is_saved_image_name("../" + name))
        self.assertFalse(is_saved_image_name("notes.txt"))

    def test_archive_plan_stays_under_tmpdir(self):
        argv = archive_plan("/tmp/triage/images", "/tmp/triage", "wal.tar.gz")
        self.assertEqual(
            ["tar", "--sort=name", "-cf", "/tmp/triage/wal.tar.gz",
             "-C", "/tmp/triage/images", "."], argv)
        with self.assertRaises(ValueError):
            archive_plan("/etc/images", "/tmp/triage", "wal.tar")
        with self.assertRaises(ValueError):
            archive_plan("/tmp/triage/../etc", "/tmp/triage", "wal.tar")
        with self.assertRaises(ValueError):
            archive_plan("/tmp/triage/images", "/tmp/triage", "../wal.tar")

    def test_archive_members_validated(self):
        good = saved_image_name(1, 0, 1, 1663, 16384, 16400, 0, "main")
        self.assertEqual([], validate_archive_members(["./", "./" + good]))
        errors = validate_archive_members(["../evil", "readme", "sub/" + good])
        self.assertEqual(3, len(errors))


if __name__ == "__main__":
    unittest.main()
