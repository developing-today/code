import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import id_core_app_model_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_0(self):
        self.assertEqual(
            m.audit({"id": "a", "version": "1", "capabilities": sorted(m.MINIMUM)})
            == [],
            True,
        )

    def test_1(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_2(self):
        self.assertEqual(
            m.audit({"id": "a", "version": "1", "capabilities": []}) == [], False
        )

    def test_3(self):
        self.assertEqual(
            m.audit(
                {
                    "id": "a",
                    "version": "1",
                    "capabilities": sorted(m.MINIMUM),
                    "ambient_authority": True,
                }
            )
            == [],
            False,
        )

    def test_4(self):
        self.assertEqual(
            m.audit(
                {
                    "id": "a",
                    "version": "1",
                    "capabilities": sorted(m.MINIMUM) + ["bogus"],
                }
            )
            == [],
            False,
        )

    def test_5(self):
        self.assertEqual(
            m.audit({"id": "a", "capabilities": sorted(m.MINIMUM)}) == [], False
        )

    def test_6(self):
        self.assertEqual(
            m.audit({"version": "1", "capabilities": sorted(m.MINIMUM)}) == [], False
        )


if __name__ == "__main__":
    unittest.main()
