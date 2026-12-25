import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from midway_platforming_checkpoint_guard import GameSlice, validate


def make(**kw):
    base = dict(game_id="x1")
    base.update(kw)
    return GameSlice(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_checkpoints_collectibles_regions_separate(self):
        self.assertTrue(
            validate([make(checkpoints_collectibles_regions_separate=False)])
        )

    def test_complete_route_recorded(self):
        self.assertTrue(validate([make(complete_route_recorded=False)]))

    def test_checkpoint_reload_verified(self):
        self.assertTrue(validate([make(checkpoint_reload_verified=False)]))

    def test_deterministic_replay(self):
        self.assertTrue(validate([make(deterministic_replay=False)]))

    def test_brief_edge_case_tested(self):
        self.assertTrue(validate([make(brief_edge_case_tested=False)]))

    def test_manifest_and_games_registered(self):
        self.assertTrue(validate([make(manifest_and_games_registered=False)]))

    def test_touch_controls_and_360px_verified(self):
        self.assertTrue(validate([make(touch_controls_and_360px_verified=False)]))


if __name__ == "__main__":
    unittest.main()
