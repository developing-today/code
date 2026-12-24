import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from routed_speech_format_policy import (
    SpeechError, check_attempt, needs_transcode, plan_transcription)

LEAVES = [{"name": "a", "capabilities": ["stt"]},
          {"name": "b", "capabilities": ["stt", "tts"]}]
OPUS = {"format": "opus", "sample_rate": 48000, "channels": 2,
        "encoding": "opus"}
WAV = {"format": "wav", "sample_rate": 16000, "channels": 1,
       "encoding": "pcm16"}

class T(unittest.TestCase):
    def test_non_target_needs_transcode(self):
        self.assertTrue(needs_transcode(OPUS))
        self.assertTrue(needs_transcode({**WAV, "sample_rate": 44100}))
        self.assertFalse(needs_transcode(WAV))
    def test_unknown_format_refused_not_passthrough(self):
        with self.assertRaises(SpeechError):
            needs_transcode({**WAV, "format": "amr"})
    def test_transcoded_once_identical_bytes_all_leaves(self):
        plan = plan_transcription(OPUS, b"raw", LEAVES,
                                  transcoded=b"wav-bytes")
        self.assertTrue(plan["transcoded_once"])
        digests = {a["audio_sha256"] for a in plan["attempts"]}
        self.assertEqual(len(digests), 1)
        self.assertTrue(check_attempt(plan, "b", b"wav-bytes"))
        self.assertFalse(check_attempt(plan, "b", b"raw"))
    def test_missing_transcoded_bytes_refused(self):
        with self.assertRaises(SpeechError):
            plan_transcription(OPUS, b"raw", LEAVES)
    def test_target_input_not_retranscoded(self):
        plan = plan_transcription(WAV, b"wav-bytes", LEAVES)
        self.assertFalse(plan["transcoded_once"])
        with self.assertRaises(SpeechError):
            plan_transcription(WAV, b"wav-bytes", LEAVES,
                               transcoded=b"again")
    def test_all_silence_zero_provider_calls(self):
        plan = plan_transcription(OPUS, b"raw", LEAVES,
                                  all_silence=True)
        self.assertEqual(plan["provider_calls"], 0)
        self.assertEqual(plan["attempts"], [])
    def test_undeclared_capability_leaf_refused(self):
        with self.assertRaises(SpeechError):
            plan_transcription(WAV, b"x",
                               [{"name": "c", "capabilities": []}])

if __name__ == "__main__":
    unittest.main()
