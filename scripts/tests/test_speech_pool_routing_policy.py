import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from speech_pool_routing_policy import Leg, Pool, billable_seconds, route, validate_pool

STT_LEG = Leg("cloudflare", "whisper", frozenset({"audio-in"}))
TTS_LEG = Leg("cloudflare", "melotts", frozenset({"audio-out"}))


class T(unittest.TestCase):
    def test_valid_pools(self):
        self.assertEqual(validate_pool(Pool("stt", (STT_LEG,))), [])
        self.assertEqual(validate_pool(Pool("tts", (TTS_LEG,))), [])

    def test_wrong_direction_leg_named(self):
        findings = validate_pool(Pool("stt", (TTS_LEG,)))
        self.assertTrue(any("audio-in" in f for f in findings))

    def test_empty_and_unknown_pool(self):
        self.assertTrue(validate_pool(Pool("stt", ())))
        self.assertTrue(validate_pool(Pool("text", (STT_LEG,))))

    def test_direction_gate(self):
        pool = Pool("stt", (STT_LEG,))
        self.assertIsNone(route(pool, request_kind="text")[0])
        self.assertIsNone(route(pool, request_kind="tts")[0])
        self.assertIsNotNone(route(pool, request_kind="stt")[0])

    def test_walled_leg_never_attempted(self):
        walled = Leg("cloudflare", "whisper", frozenset({"audio-in"}), walled=True)
        pool = Pool("stt", (walled, Leg("other", "whisper", frozenset({"audio-in"}))))
        self.assertEqual(route(pool, request_kind="stt")[0].provider, "other")
        self.assertIsNone(route(Pool("stt", (walled,)), request_kind="stt")[0])

    def test_unhealthy_fails_over(self):
        sick = Leg("cloudflare", "whisper", frozenset({"audio-in"}), healthy=False)
        pool = Pool("stt", (sick, Leg("other", "whisper", frozenset({"audio-in"}))))
        self.assertEqual(route(pool, request_kind="stt")[0].provider, "other")

    def test_stt_silence_trimmed_tts_not(self):
        self.assertEqual(
            billable_seconds("stt", audio_seconds=10.0, silence_seconds=4.0)[0], 6.0
        )
        self.assertEqual(
            billable_seconds("tts", audio_seconds=10.0, silence_seconds=4.0)[0], 10.0
        )

    def test_bad_durations_refused(self):
        self.assertEqual(
            billable_seconds("stt", audio_seconds=5.0, silence_seconds=9.0)[0], 0.0
        )
        self.assertEqual(
            billable_seconds("stt", audio_seconds=-1.0, silence_seconds=0.0)[0], 0.0
        )
        self.assertEqual(
            billable_seconds("text", audio_seconds=5.0, silence_seconds=0.0)[0], 0.0
        )


if __name__ == "__main__":
    unittest.main()
