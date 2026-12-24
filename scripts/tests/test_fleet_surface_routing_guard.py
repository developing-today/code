import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_surface_routing_guard import (
    SurfaceError, call_plan, credential_plan,
    direct_call_decision, resolve)

class T(unittest.TestCase):
    def test_auto_resolution(self):
        rec = resolve("opencode")
        self.assertEqual(rec["url"], "http://localhost:4096/")
        self.assertEqual(rec["source"], "auto")
    def test_explicit_flag_overrides(self):
        rec = resolve("openchamber", host="amd-6", port=8080)
        self.assertEqual(rec["url"], "http://amd-6:8080/")
        self.assertEqual(rec["source"], "explicit")
    def test_socket_and_binary(self):
        rec = resolve("opencode", socket="/run/oc.sock")
        self.assertEqual(rec["transport"], "socket")
        self.assertEqual(resolve("id")["transport"], "binary")
        self.assertEqual(resolve("mcpx")["transport"], "binary")
    def test_custom_path_used_raw(self):
        rec = resolve("openchamber", endpoint_path="/custom/abc")
        self.assertTrue(rec["url"].endswith("/custom/abc"))
        with self.assertRaises(SurfaceError):
            resolve("openchamber", endpoint_path="relative")
    def test_unknown_service(self):
        with self.assertRaises(SurfaceError):
            resolve("bogus")
        with self.assertRaises(SurfaceError):
            resolve("opencode", port=0)
    def test_passthrough_preserves_args(self):
        plan = call_plan("id", ["verify", "--json"])
        self.assertEqual(plan["args"], ["verify", "--json"])
        self.assertFalse(plan["raw"])
    def test_raw_mode_explicit(self):
        with self.assertRaises(SurfaceError):
            call_plan("opencode", [], raw=True)
        plan = call_plan("opencode", [], raw=True,
                         raw_body="{}", endpoint_path="/raw")
        self.assertTrue(plan["raw"])
        self.assertEqual(plan["raw_body"], "{}")
    def test_credentials_and_direct_refusal(self):
        auto = credential_plan("mcpx")
        self.assertEqual(auto["source"], "auto")
        self.assertFalse(auto["log_value"])
        self.assertEqual(
            credential_plan("mcpx", caller_supplied=True)
            ["source"], "caller")
        self.assertFalse(
            direct_call_decision("opencode", "direct")["allowed"])
        self.assertTrue(
            direct_call_decision("opencode", "fleet")["allowed"])

if __name__ == "__main__":
    unittest.main()
