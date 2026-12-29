import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import audio_primitives as ap


class AudioPrimitivesTest(unittest.TestCase):
    def test_caption_required(self):
        with self.assertRaises(ValueError):
            ap.validate({"kind": "audio-cue"})

    def test_unknown_kind_refused(self):
        with self.assertRaises(ValueError):
            ap.validate({"kind": "laser", "caption": "pew"})

    def test_gain_clamped(self):
        n = ap.validate({"kind": "ambient-loop", "caption": "rain", "gain": 4})
        self.assertEqual(n["gain"], 1.0)

    def test_blob_score_needs_digest(self):
        with self.assertRaises(ValueError):
            ap.validate({"kind": "music-score", "caption": "theme", "format": "blob"})

    def test_spatial_pan_and_bounds(self):
        plan = ap.degrade(
            {"kind": "spatial-source", "caption": "bell", "position": [3, 0, 4]}, "web"
        )
        self.assertEqual(plan["pan"], 0.6)
        with self.assertRaises(ValueError):
            ap.validate(
                {"kind": "spatial-source", "caption": "x", "position": [99999, 0, 0]}
            )

    def test_terminal_bell_only_for_cues(self):
        self.assertTrue(
            ap.degrade({"kind": "audio-cue", "caption": "ding"}, "terminal")["bell"]
        )
        self.assertFalse(
            ap.degrade({"kind": "ambient-loop", "caption": "rain"}, "terminal")["bell"]
        )

    def test_transcript_speech_is_text(self):
        plan = ap.degrade(
            {"kind": "speech-utterance", "caption": "greeting", "text": "hello"},
            "transcript",
        )
        self.assertEqual(plan["line"], "hello")


if __name__ == "__main__":
    unittest.main()
