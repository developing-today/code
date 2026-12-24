import sys, unittest, pathlib, copy

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import pm_launch_receipt_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()), [])

    def test_empty(self):
        self.assertNotEqual(m.audit({}), [])

    def test_drop_0(self):
        d = copy.deepcopy(m.good())
        d.pop("receipt", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_1(self):
        d = copy.deepcopy(m.good())
        d.pop("receipt_before_handoff", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_2(self):
        d = copy.deepcopy(m.good())
        d.pop("binding_comment", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_3(self):
        d = copy.deepcopy(m.good())
        d.pop("acceptance_fixture", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_4(self):
        d = copy.deepcopy(m.good())
        d.pop("refusal_recorded_verbatim", None)
        self.assertNotEqual(m.audit(d), [])


if __name__ == "__main__":
    unittest.main()
