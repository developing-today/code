import sys, unittest

sys.path.insert(0, "scripts")
from midway_puzzle_access_guard import MidwayPuzzleAccessSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_keyboard_input(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["keyboard_input"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_labelled_touch(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["labelled_touch"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_undo_restores_state(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["undo_restores_state"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_non_colour_cue(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["non_colour_cue"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_level_solvable_proven(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["level_solvable_proven"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_muted_path(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["muted_path"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)

    def test_catalogue_row(self):
        kw = dict(
            name="g",
            keyboard_input=True,
            labelled_touch=True,
            undo_restores_state=True,
            non_colour_cue=True,
            level_solvable_proven=True,
            muted_path=True,
            catalogue_row=True,
            web_adapter=True,
        )
        kw["catalogue_row"] = False
        self.assertEqual(len(validate([MidwayPuzzleAccessSlice(**kw)])), 1)


if __name__ == "__main__":
    unittest.main()
