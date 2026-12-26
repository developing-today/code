import sys, unittest

sys.path.insert(0, "scripts")
import pathbuf_join_containment_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate({**g.GOOD, **{}}), [])

    def test_parent_allowed(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"rejected_components": ["RootDir", "Prefix"]}}),
            ["component-not-rejected:ParentDir"],
        )

    def test_validate_after(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"validate_before_join": False}}),
            ["validation-after-join"],
        )

    def test_string_check(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    **{"containment_check": "startswith", "string_prefix_check": True},
                }
            ),
            ["containment-not-componentwise", "string-prefix-check-used"],
        )

    def test_symlink(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"symlink_escape": "follow"}}),
            ["symlink-escape-unhandled"],
        )

    def test_empty(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"empty_or_dot_input": "join-anyway"}}),
            ["empty-input-ambiguous"],
        )

    def test_unnamed(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"error_names_input": False}}),
            ["error-input-unnamed"],
        )

    def test_unaudited(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"audited_join_sites": 0}}),
            ["join-sites-unaudited"],
        )


if __name__ == "__main__":
    unittest.main()
