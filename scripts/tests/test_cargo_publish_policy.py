import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from cargo_publish_policy import check_manifest, parse_publish_line, self_check


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_missing_publish(self):
        self.assertTrue(check_manifest({"package": {"name": "x"}}))

    def test_publish_true(self):
        self.assertTrue(check_manifest({"package": {"name": "x", "publish": True}}))

    def test_publish_false_ok(self):
        self.assertEqual(
            check_manifest({"package": {"name": "x", "publish": False}}), []
        )

    def test_undeclared_registry(self):
        self.assertTrue(
            check_manifest(
                {"package": {"name": "x", "publish": ["nope"]}, "registries": {}}
            )
        )

    def test_git_index_finding(self):
        m = {
            "package": {"name": "x", "publish": False},
            "registries": {"r": {"index": "https://example.invalid/index.git"}},
        }
        self.assertTrue(any("sparse" in f for f in check_manifest(m)))

    def test_sparse_ok(self):
        m = {
            "package": {"name": "x", "publish": ["r"]},
            "registries": {"r": {"index": "sparse+https://example.invalid/"}},
        }
        self.assertEqual(check_manifest(m), [])

    def test_parse(self):
        self.assertEqual(
            parse_publish_line("[package]\npublish = false\n"), (True, False)
        )
        self.assertEqual(
            parse_publish_line("[dependencies]\npublish = false\n"), (False, None)
        )
        self.assertEqual(
            parse_publish_line("[package]\npublish.workspace = true\n"),
            (True, "workspace"),
        )


if __name__ == "__main__":
    unittest.main()
