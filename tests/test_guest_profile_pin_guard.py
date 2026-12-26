import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import guest_profile_pin_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    P = {
        "name": "p",
        "abi": "1",
        "compiler_dialect": "d",
        "app_identity": "a",
        "state_codec": "1",
    }

    def test_ok(self):
        self.assertEqual(m.audit(self.P, dict(self.P)), [])

    def test_missing(self):
        self.assertTrue(m.audit(self.P, {}))

    def test_mismatch(self):
        self.assertTrue(m.audit(self.P, dict(self.P, abi="2")))

    def test_floating(self):
        self.assertTrue(m.audit(dict(self.P, floating=True), dict(self.P)))

    def test_replay_unnamed(self):
        self.assertTrue(m.audit(self.P, dict(self.P, replay=True)))

    def test_replay_mismatch(self):
        self.assertTrue(m.audit(self.P, dict(self.P, replay=True, replay_profile="x")))

    def test_profile_missing(self):
        self.assertTrue(m.audit({}, dict(self.P)))


if __name__ == "__main__":
    unittest.main()
