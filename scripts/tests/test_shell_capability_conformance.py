import importlib.util, sys, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "shell_capability_conformance.py"
spec = importlib.util.spec_from_file_location("shell_capability_conformance", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class T(unittest.TestCase):
    def phone(self, **kw):
        d = dict(
            name="phone",
            kind="pwa",
            capabilities=frozenset(
                {"world-read", "world-write", "offline-read", "touch", "camera"}
            ),
            providers=("cam",),
        )
        d.update(kw)
        return mod.ShellProfile(**d)

    def test_valid_profile(self):
        self.assertTrue(mod.validate_profile(self.phone()).ok)

    def test_offline_required_for_pwa(self):
        p = self.phone(capabilities=frozenset({"world-read", "touch"}))
        self.assertFalse(mod.validate_profile(p).ok)

    def test_unknown_kind_and_capability(self):
        p = self.phone(
            kind="watch",
            capabilities=frozenset({"world-read", "offline-read", "telepathy"}),
        )
        r = mod.validate_profile(p)
        self.assertFalse(r.ok)
        self.assertEqual(len(r.findings), 2)

    def test_camera_needs_provider(self):
        self.assertFalse(mod.validate_profile(self.phone(providers=())).ok)

    def test_conformance_missing(self):
        self.assertFalse(mod.conformance(self.phone(), {"sensors"}).ok)
        self.assertTrue(mod.conformance(self.phone(), {"world-read", "camera"}).ok)

    def test_demo_never_passes(self):
        self.assertFalse(mod.conformance(self.phone(demo_only=True), {"world-read"}).ok)

    def test_honest_presentation(self):
        self.assertTrue(mod.honest_presentation(self.phone(), {"world-read"}).ok)
        self.assertFalse(mod.honest_presentation(self.phone(), {"sensors"}).ok)

    def test_reconnect_plan(self):
        self.assertEqual(mod.reconnect_plan(9, 9, 0), "current")
        self.assertEqual(mod.reconnect_plan(5, 9, 0), "catch-up")
        self.assertEqual(mod.reconnect_plan(1, 9, 3), "resync")
        self.assertEqual(mod.reconnect_plan(10, 9, 0), "resync")
        with self.assertRaises(ValueError):
            mod.reconnect_plan(-1, 9, 0)


if __name__ == "__main__":
    unittest.main()
