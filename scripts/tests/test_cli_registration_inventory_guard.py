import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cli_registration_inventory_guard import Registration, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate([Registration("fleet dep"), Registration("fleet queue")]), []
        )

    def test_dup(self):
        self.assertTrue(
            validate([Registration("fleet dep"), Registration("fleet dep")])
        )

    def test_competing(self):
        self.assertTrue(
            validate(
                [
                    Registration("fleet dep", registrar="a"),
                    Registration("fleet note", registrar="b"),
                ]
            )
        )

    def test_no_note(self):
        self.assertTrue(validate([Registration("fleet dep", compatibility_note=None)]))

    def test_replaces_queue(self):
        self.assertTrue(
            validate([Registration("fleet queue", replaces_preserved=True)])
        )

    def test_replaces_repo_queue(self):
        self.assertTrue(validate([Registration("repo-queue", replaces_preserved=True)]))

    def test_preserved_kept(self):
        self.assertEqual(validate([Registration("repo-queue")]), [])

    def test_empty(self):
        self.assertEqual(validate([]), [])


if __name__ == "__main__":
    unittest.main()
