import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tui_shell_policy import (TuiError, contract_relation, draw_intent,
                              layout, session_mode)

class T(unittest.TestCase):
    def test_three_panels_wide(self):
        lay = layout(160)
        self.assertEqual((lay["selector"], lay["room"], lay["chat"]),
                         (32, 96, 32))
    def test_narrow_uses_overlays(self):
        lay = layout(60)
        self.assertEqual(lay["room"], 60)
        self.assertEqual(lay["overlays"], ["selector", "chat"])
    def test_uncached_blob_rides_inline(self):
        d = draw_intent("b1", 64, 16, 256, 256, False, b"bytes")
        self.assertTrue(d["inline"]); self.assertEqual(d["protocol"], "kitty")
    def test_uncached_without_bytes_refused(self):
        with self.assertRaises(TuiError):
            draw_intent("b1", 0, 0, 10, 10, False)
    def test_cached_must_not_resend(self):
        with self.assertRaises(TuiError):
            draw_intent("b1", 0, 0, 10, 10, True, b"bytes")
        self.assertFalse(draw_intent("b1", 0, 0, 10, 10, True)["inline"])
    def test_modes_local_and_iroh_never_ssh(self):
        self.assertEqual(session_mode("local", False)["mode"], "local")
        self.assertTrue(session_mode("iroh-remote", False)["degraded"])
        with self.assertRaises(TuiError):
            session_mode("ssh", True)
    def test_contract_relation(self):
        rel = contract_relation()
        self.assertIn("783", rel["implements"])
        self.assertIn("native-filesystem", rel["adds"])

if __name__ == "__main__":
    unittest.main()
