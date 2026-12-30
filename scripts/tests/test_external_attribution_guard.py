import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from external_attribution_guard import Attribution, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([Attribution("e1")]), [])

    def test_uncertain_attributed(self):
        self.assertTrue(validate([Attribution("e1", origin_certain=False)]))

    def test_uncertain_ok(self):
        self.assertEqual(
            validate(
                [
                    Attribution(
                        "e1",
                        origin_certain=False,
                        classified_as="uncertain",
                        principal=None,
                        operation=None,
                    )
                ]
            ),
            [],
        )

    def test_no_principal(self):
        self.assertTrue(validate([Attribution("e1", principal=None)]))

    def test_no_operation(self):
        self.assertTrue(validate([Attribution("e1", operation=None)]))

    def test_empty_source(self):
        self.assertTrue(validate([Attribution("e1", external_source="")]))

    def test_two_classifiers(self):
        self.assertTrue(validate([Attribution("e1", classifier_count=2)]))

    def test_two_writers(self):
        self.assertTrue(validate([Attribution("e1", writer_count=2)]))


if __name__ == "__main__":
    unittest.main()
