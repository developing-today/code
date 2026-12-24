import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import store_port_boundary_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_0(self):
        self.assertEqual(m.audit({"ports": ["blob"]}) == [], True)

    def test_1(self):
        self.assertEqual(m.audit({"ports": []}) == [], False)

    def test_2(self):
        self.assertEqual(m.audit({"ports": ["record", "blob"]}) == [], False)

    def test_3(self):
        self.assertEqual(m.audit({"ports": ["nope"]}) == [], False)

    def test_4(self):
        self.assertEqual(
            m.audit({"ports": ["record"], "emulates_weaker": True}) == [], False
        )

    def test_5(self):
        self.assertEqual(
            m.audit({"ports": ["record"], "unsupported": True}) == [], False
        )

    def test_6(self):
        self.assertEqual(m.audit({"ports": ["record"], "flattened": True}) == [], False)


if __name__ == "__main__":
    unittest.main()
