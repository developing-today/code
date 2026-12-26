import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from otel_filelog_truncate_policy import validate_config, validate_receiver


class TruncatePolicyTest(unittest.TestCase):
    def test_good_copy_truncate(self):
        cfg = {
            "receivers": {
                "filelog": {
                    "on_truncate": "read_whole_file",
                    "polls_to_archive": 5,
                    "storage": "fs",
                }
            },
            "extensions": {"fs": {}},
        }
        self.assertEqual(validate_config(cfg, "copy_truncate"), [])

    def test_missing_on_truncate_flagged(self):
        f = validate_receiver(
            "filelog", {"polls_to_archive": 5, "storage": "fs"}, "rename"
        )
        self.assertEqual(len(f), 1)

    def test_invalid_on_truncate(self):
        f = validate_receiver("filelog", {"on_truncate": "rewind"}, "none")
        self.assertEqual(len(f), 1)

    def test_copy_truncate_ignore_loses_lines(self):
        f = validate_receiver(
            "filelog",
            {"on_truncate": "ignore", "polls_to_archive": 5, "storage": "fs"},
            "copy_truncate",
        )
        self.assertEqual(len(f), 1)

    def test_rename_read_whole_file_flagged(self):
        f = validate_receiver(
            "filelog",
            {"on_truncate": "read_whole_file", "polls_to_archive": 5, "storage": "fs"},
            "rename",
        )
        self.assertEqual(len(f), 1)

    def test_polls_too_low(self):
        f = validate_receiver(
            "filelog",
            {"on_truncate": "read_new", "polls_to_archive": 1, "storage": "fs"},
            "rename",
        )
        self.assertEqual(len(f), 1)

    def test_polls_without_storage(self):
        f = validate_receiver(
            "filelog", {"on_truncate": "read_new", "polls_to_archive": 5}, "rename"
        )
        self.assertEqual(len(f), 1)

    def test_undefined_storage_extension(self):
        cfg = {
            "receivers": {
                "filelog": {
                    "on_truncate": "read_new",
                    "polls_to_archive": 5,
                    "storage": "nope",
                }
            }
        }
        self.assertEqual(len(validate_config(cfg, "rename")), 1)


if __name__ == "__main__":
    unittest.main()
