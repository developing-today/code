import sys, unittest, pathlib, copy

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import hydration_generation_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()), [])

    def test_empty(self):
        self.assertNotEqual(m.audit({}), [])

    def test_drop_0(self):
        d = copy.deepcopy(m.good())
        d.pop("staged_before_publish", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_1(self):
        d = copy.deepcopy(m.good())
        d.pop("validation_before_pointer", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_2(self):
        d = copy.deepcopy(m.good())
        d.pop("atomic_pointer_update", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_3(self):
        d = copy.deepcopy(m.good())
        d.pop("manifest_hashes", None)
        self.assertNotEqual(m.audit(d), [])

    def test_drop_4(self):
        d = copy.deepcopy(m.good())
        d.pop("previous_generation_retained", None)
        self.assertNotEqual(m.audit(d), [])


if __name__ == "__main__":
    unittest.main()
