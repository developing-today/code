import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from kitty_fastpath_policy import (
    KittyError, decode_key_event, dirty_rect_plan,
    shm_transfer_plan, sync_output_plan)

class T(unittest.TestCase):
    def test_shm_immediate_unlink(self):
        p = shm_transfer_plan("/frame-1", 800, 600)
        self.assertEqual(p["unlink"], "immediate_after_open")
        self.assertEqual(p["size"], 800 * 600 * 4)
    def test_shm_name_shape(self):
        for bad in ("frame", "/a/b", "/", "/a b"):
            with self.assertRaises(KittyError):
                shm_transfer_plan(bad, 10, 10)
    def test_shm_size_bound(self):
        with self.assertRaises(KittyError):
            shm_transfer_plan("/big", 16384, 16384)
    def test_dirty_rect_inside(self):
        p = dirty_rect_plan(800, 600, {"x": 10, "y": 10,
                                       "width": 100, "height": 50})
        self.assertFalse(p["full_frame"])
        with self.assertRaises(KittyError):
            dirty_rect_plan(800, 600, {"x": 750, "y": 0,
                                       "width": 100, "height": 50})
    def test_dirty_rect_empty_refused(self):
        with self.assertRaises(KittyError):
            dirty_rect_plan(800, 600, {"x": 0, "y": 0,
                                       "width": 0, "height": 10})
    def test_sync_only_when_gated(self):
        self.assertTrue(sync_output_plan("reset")["sync"])
        self.assertFalse(sync_output_plan("unsupported")["sync"])
        with self.assertRaises(KittyError):
            sync_output_plan("maybe")
    def test_key_events(self):
        self.assertEqual(decode_key_event(97)["kind"], "press")
        self.assertEqual(decode_key_event(97, 2)["kind"], "repeat")
        self.assertEqual(decode_key_event(97, 3)["kind"], "release")
        with self.assertRaises(KittyError):
            decode_key_event(97, 4)

if __name__ == "__main__":
    unittest.main()
