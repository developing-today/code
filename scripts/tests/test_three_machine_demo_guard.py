import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from three_machine_demo_guard import Demo, validate


def make(**kw):
    base = dict(demo_id="d1")
    base.update(kw)
    return Demo(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_three_distinct(self):
        self.assertTrue(validate([make(player_machines=("actions", "laptop"))]))

    def test_compile_once(self):
        self.assertTrue(validate([make(compile_count=2)]))

    def test_artifact_id(self):
        self.assertTrue(validate([make(artifact_id="")]))

    def test_downloaded(self):
        self.assertTrue(validate([make(joiners_downloaded_artifact=False)]))

    def test_never_rebuild(self):
        self.assertTrue(validate([make(joiners_rebuilt=True)]))

    def test_game_completes(self):
        self.assertTrue(validate([make(game_completed=False)]))

    def test_record_parent(self):
        self.assertTrue(validate([make(record_on_parent=False)]))


if __name__ == "__main__":
    unittest.main()
