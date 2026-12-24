import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tilt_navigation_policy import (
    TiltError,
    calibrate,
    lifecycle,
    replay,
    validate_sample,
)


def sample(y, ts):
    return {
        "x": 0,
        "y": y,
        "z": 0,
        "unit": "rad/s",
        "handedness": "right",
        "timestamp_ms": ts,
        "clock_origin": "session",
    }


class T(unittest.TestCase):
    def test_flick_left_right_one_action_per_gesture(self):
        trace = [sample(1.5, 0), sample(1.8, 33), sample(0, 66), sample(-1.5, 99)]
        self.assertEqual(replay(trace), ["right", "left"])

    def test_dead_zone_produces_no_action(self):
        self.assertEqual(replay([sample(0.2, 0), sample(-0.2, 33)]), [])

    def test_null_axis_is_unusable_not_zero(self):
        bad = sample(0, 0)
        bad["y"] = None
        with self.assertRaises(TiltError):
            validate_sample(bad)

    def test_attitude_units_refused(self):
        bad = sample(0, 0)
        bad["unit"] = "degrees"
        with self.assertRaises(TiltError):
            validate_sample(bad)

    def test_clock_step_back_breaks_run(self):
        with self.assertRaises(TiltError):
            replay([sample(0, 100), sample(0, 50)])

    def test_calibration_offsets_neutral(self):
        neutral = calibrate([sample(0.5, 0), sample(0.5, 33)])
        self.assertEqual(replay([sample(0.5, 66)], neutral), [])
        with self.assertRaises(TiltError):
            calibrate([])

    def test_lifecycle_explicit_activation_and_stops(self):
        self.assertEqual(lifecycle("idle", "activate"), "active")
        self.assertEqual(lifecycle("active", "background"), "idle")
        self.assertEqual(lifecycle("active", "revoked"), "revoked")
        with self.assertRaises(TiltError):
            lifecycle("idle", "blur")


if __name__ == "__main__":
    unittest.main()
