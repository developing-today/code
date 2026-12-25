import sys, unittest

sys.path.insert(0, "scripts")
from midway_arcade_timing_guard import MidwayArcadeTimingSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_bounded_integer_physics(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["bounded_integer_physics"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_manual_step(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["manual_step"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_input_tape_tested(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["input_tape_tested"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_tape_equal_across_rates(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["tape_equal_across_rates"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_late_input_penalty_tested(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["late_input_penalty_tested"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_catalogue_row(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["catalogue_row"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)

    def test_web_adapter(self):
        kw = dict(
            name="g",
            bounded_integer_physics=True,
            manual_step=True,
            input_tape_tested=True,
            tape_equal_across_rates=True,
            late_input_penalty_tested=True,
            catalogue_row=True,
            web_adapter=True,
            stdio_adapter=True,
        )
        kw["web_adapter"] = False
        self.assertEqual(len(validate([MidwayArcadeTimingSlice(**kw)])), 1)


if __name__ == "__main__":
    unittest.main()
