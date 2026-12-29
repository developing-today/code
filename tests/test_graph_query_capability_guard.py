import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import graph_query_capability_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_0(self):
        self.assertEqual(
            m.audit(
                {
                    "access": "capability",
                    "capability": "g",
                    "sensitivity": "public",
                    "bounded": True,
                }
            )
            == [],
            True,
        )

    def test_1(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_2(self):
        self.assertEqual(
            m.audit(
                {
                    "access": "login",
                    "capability": "g",
                    "sensitivity": "public",
                    "bounded": True,
                }
            )
            == [],
            False,
        )

    def test_3(self):
        self.assertEqual(
            m.audit(
                {
                    "access": "capability",
                    "capability": "g",
                    "sensitivity": "sensitive",
                    "bounded": True,
                }
            )
            == [],
            False,
        )

    def test_4(self):
        self.assertEqual(
            m.audit(
                {"access": "capability", "capability": "g", "sensitivity": "public"}
            )
            == [],
            False,
        )

    def test_5(self):
        self.assertEqual(
            m.audit(
                {
                    "access": "capability",
                    "capability": "g",
                    "sensitivity": "public",
                    "bounded": True,
                    "raw_store_credentials": True,
                }
            )
            == [],
            False,
        )

    def test_6(self):
        self.assertEqual(
            m.audit(
                {
                    "access": "capability",
                    "capability": "g",
                    "sensitivity": "public",
                    "bounded": True,
                    "write": True,
                }
            )
            == [],
            False,
        )


if __name__ == "__main__":
    unittest.main()
