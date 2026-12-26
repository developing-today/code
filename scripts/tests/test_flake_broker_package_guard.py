import sys, unittest

sys.path.insert(0, "scripts")
import flake_broker_package_guard as g


class T(unittest.TestCase):
    def v(self, **k):
        return g.validate({**g.GOOD, **k})

    def test_good(self):
        self.assertEqual(self.v(), [])

    def test_rev(self):
        self.assertEqual(self.v(flake_rev="zzz"), ["flake-rev-not-pinned"])

    def test_exec(self):
        self.assertEqual(
            self.v(exec_start="/home/user/.local/bin/fleet"),
            ["exec-start-not-nix-store"],
        )

    def test_shadow(self):
        self.assertEqual(self.v(shadow_binary=True), ["shadow-binary-present"])

    def test_copy(self):
        self.assertEqual(self.v(manual_copy=True), ["manual-binary-copy"])

    def test_version(self):
        self.assertEqual(self.v(version="9.9"), ["version-not-pinned"])

    def test_rollback(self):
        self.assertEqual(
            self.v(rollback_generation_retained=False), ["rollback-generation-missing"]
        )

    def test_health(self):
        self.assertEqual(
            self.v(health_verified_after_switch=False), ["health-not-verified"]
        )


if __name__ == "__main__":
    unittest.main()
