"""OTel filelogreceiver checkpoint/rotation tests (#25953)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "otel_filelog_checkpoint.py"
spec = importlib.util.spec_from_file_location("otel_filelog_checkpoint", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

GOOD = {"receivers": {"filelog": {"include": ["/var/log/*.log"],
                                   "storage": "file_storage",
                                   "start_at": "end"}},
        "extensions": {"file_storage": {"directory": "/var/lib/otel"}}}


class FilelogCheckpointTest(unittest.TestCase):
    def test_good_pipeline_has_no_findings(self):
        self.assertEqual(mod.validate_pipeline(GOOD), [])

    def test_missing_storage_flagged(self):
        cfg = {"receivers": {"filelog": {"include": ["/x"]}}}
        self.assertTrue(any("no storage" in f
                            for f in mod.validate_pipeline(cfg)))

    def test_undefined_storage_extension_flagged(self):
        cfg = {"receivers": {"filelog": {"include": ["/x"],
                                         "storage": "file_storage"}},
               "extensions": {}}
        self.assertTrue(any("not defined" in f
                            for f in mod.validate_pipeline(cfg)))

    def test_invalid_start_at_flagged(self):
        cfg = {"receivers": {"filelog": {"include": ["/x"],
                                         "storage": "file_storage",
                                         "start_at": "middle"}},
               "extensions": {"file_storage": {"directory": "/d"}}}
        self.assertTrue(any("start_at" in f
                            for f in mod.validate_pipeline(cfg)))

    def test_checkpoint_survives_restart(self):
        offset, reason = mod.resume_offset(
            {"inode": 7, "offset": 40}, inode=7, size=100)
        self.assertEqual(offset, 40)
        self.assertIn("survived", reason)

    def test_no_checkpoint_start_at_end_skips(self):
        offset, _ = mod.resume_offset(None, inode=7, size=100, start_at="end")
        self.assertEqual(offset, 100)

    def test_no_checkpoint_start_at_beginning_replays(self):
        offset, _ = mod.resume_offset(
            None, inode=7, size=100, start_at="beginning")
        self.assertEqual(offset, 0)

    def test_inode_change_and_truncation_restart_from_zero(self):
        self.assertEqual(mod.resume_offset(
            {"inode": 7, "offset": 40}, inode=8, size=100)[0], 0)
        self.assertEqual(mod.resume_offset(
            {"inode": 7, "offset": 140}, inode=7, size=100)[0], 0)

    def test_rotation_drain_modes(self):
        drain = mod.rotation_drain(old_size=100, checkpoint_offset=40)
        self.assertEqual(drain["mode"], "rename")
        self.assertEqual(drain["unread_bytes"], 60)
        trunc = mod.rotation_drain(old_size=10, checkpoint_offset=40)
        self.assertEqual(trunc["mode"], "copy-truncate")


if __name__ == "__main__":
    unittest.main()
