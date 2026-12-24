import sys, unittest

sys.path.insert(0, "scripts")
from board_theme_publish_guard import ThemePublish, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate(
                [
                    ThemePublish(
                        "t1",
                        "theme-1",
                        "sandbox",
                        True,
                        True,
                        True,
                        True,
                        False,
                        True,
                        True,
                    )
                ]
            ),
            [],
        )

    def test_missing_ref(self):
        self.assertTrue(
            any(
                "theme_ref" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "",
                            "sandbox",
                            True,
                            True,
                            True,
                            True,
                            False,
                            True,
                            True,
                        )
                    ]
                )
            )
        )

    def test_bad_mode(self):
        self.assertTrue(
            any(
                "foreign_theme_mode" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1", "r", "yolo", True, True, True, True, False, True, True
                        )
                    ]
                )
            )
        )

    def test_foreign_honor(self):
        self.assertTrue(
            any(
                "foreign" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "r",
                            "honor",
                            True,
                            True,
                            True,
                            True,
                            False,
                            True,
                            True,
                        )
                    ]
                )
            )
        )

    def test_no_legacy(self):
        self.assertTrue(
            any(
                "legacy" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "r",
                            "sandbox",
                            False,
                            True,
                            True,
                            True,
                            False,
                            True,
                            True,
                        )
                    ]
                )
            )
        )

    def test_no_roundtrip(self):
        self.assertTrue(
            any(
                "round-trip" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "r",
                            "sandbox",
                            True,
                            False,
                            True,
                            True,
                            False,
                            True,
                            True,
                        )
                    ]
                )
            )
        )

    def test_unwired_undeclared(self):
        self.assertTrue(
            any(
                "pending" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "r",
                            "sandbox",
                            True,
                            True,
                            False,
                            True,
                            False,
                            True,
                            True,
                        )
                    ]
                )
            )
        )

    def test_no_report(self):
        self.assertTrue(
            any(
                "validation report" in x
                for x in validate(
                    [
                        ThemePublish(
                            "t1",
                            "r",
                            "sandbox",
                            True,
                            True,
                            True,
                            True,
                            False,
                            False,
                            True,
                        )
                    ]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
