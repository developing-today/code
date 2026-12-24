import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import fleet_ca_design_mill_guard as M


class T(unittest.TestCase):
    def test_ok(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "children": [{"id": 1, "linked": True, "testable": True}],
            }
        )
        self.assertEqual(r, [])

    def test_precedence(self):
        r = M.validate(
            {
                "sources_precedence": ["historical"],
                "requirements_preserved": True,
                "children": [{"id": 1, "linked": True, "testable": True}],
            }
        )
        self.assertTrue(any(x.startswith("source-precedence") for x in r), r)

    def test_dropped(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "children": [{"id": 1, "linked": True, "testable": True}],
            }
        )
        self.assertTrue(any(x.startswith("requirements-dropped") for x in r), r)

    def test_secret(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "contains_secret_material": True,
                "children": [{"id": 1, "linked": True, "testable": True}],
            }
        )
        self.assertTrue(any(x.startswith("secret-material") for x in r), r)

    def test_unlinked(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "children": [{"id": 2, "testable": True}],
            }
        )
        self.assertTrue(any(x.startswith("unlinked-child:2") for x in r), r)

    def test_untestable(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "children": [{"id": 3, "linked": True}],
            }
        )
        self.assertTrue(any(x.startswith("untestable-child:3") for x in r), r)

    def test_closed_gate(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "children": [
                    {"id": 4, "linked": True, "testable": True, "closed": True}
                ],
            }
        )
        self.assertTrue(any(x.startswith("closed-without-gate:4") for x in r), r)

    def test_epic_design(self):
        r = M.validate(
            {
                "sources_precedence": M.PRECEDENCE,
                "requirements_preserved": True,
                "design_complete": True,
                "epic_closed": True,
                "children": [{"id": 5, "linked": True, "testable": True}],
            }
        )
        self.assertTrue(any(x.startswith("epic-closed-on-design") for x in r), r)


if __name__ == "__main__":
    unittest.main()
