"""Oracles for enrich.py (#37138 classify scheduling).

- sensitivity oracle: only public/internal (+ legacy shareable/personal)
  ever lease hosted; private/sensitive never do.
- idempotency oracle: job_id is a pure function of content+task+schema.
- cap oracle: neuron estimate grows with text and stays positive.
- threshold oracle: low/missing confidence and sensitivity raises queue
  for human review; sensitivity is never lowered.
- batch oracle: router submit/retrieve maps answers back by content
  hash and isolates per-item errors.
"""

import io
import json
import unittest

import enrich


def answers(
    kind="code",
    kind_c=0.9,
    topic="fleet-repos",
    topic_c=0.8,
    sens="internal",
    sens_c=0.9,
    secret=0.01,
    raise_p=0.01,
):
    return {
        "kind": {"choice": kind, "confidence": kind_c},
        "topic": {"choice": topic, "confidence": topic_c},
        "sensitivity": {"choice": sens, "confidence": sens_c},
        "contains_secret_like": {"probability": secret},
        "sensitivity_raise": {"probability": raise_p},
    }


class SensitivityOracle(unittest.TestCase):
    def test_only_lowest_two_tiers_eligible(self):
        for good in ("public", "internal", "shareable", "personal"):
            self.assertTrue(enrich.eligible(good), good)
        for bad in (
            "private",
            "sensitive",
            "local-only",
            "secret-bearing",
            "excluded_personal_life",
            None,
            "",
            "unknown",
        ):
            self.assertFalse(enrich.eligible(bad), bad)

    def test_canonical_tier_mapping(self):
        self.assertEqual(enrich.canonical_tier("shareable"), "public")
        self.assertEqual(enrich.canonical_tier("personal"), "internal")
        self.assertEqual(enrich.canonical_tier("local-only"), "private")
        self.assertEqual(enrich.canonical_tier("secret-bearing"), "sensitive")
        self.assertIsNone(enrich.canonical_tier(None))


class IdempotencyOracle(unittest.TestCase):
    def test_job_id_stable_and_content_keyed(self):
        self.assertEqual(enrich.job_id("abc"), enrich.job_id("abc"))
        self.assertNotEqual(enrich.job_id("abc"), enrich.job_id("abd"))


class CapOracle(unittest.TestCase):
    def test_estimates_positive_and_monotone(self):
        small = enrich.est_neurons(enrich.est_tokens("x" * 100))
        big = enrich.est_neurons(enrich.est_tokens("x" * 100_000))
        self.assertGreater(small, 0)
        self.assertGreater(big, small)


class ThresholdOracle(unittest.TestCase):
    def test_confident_classification_not_queued(self):
        v = enrich.assess(answers(), "personal", 0.55, 0.5)
        self.assertEqual(v["kind"], "code")
        self.assertEqual(v["topic"], "fleet-repos")
        self.assertEqual(v["sensitivity_effective"], "internal")
        self.assertEqual(v["review_reasons"], [])

    def test_low_confidence_queued(self):
        v = enrich.assess(answers(topic_c=0.3), "internal", 0.55, 0.5)
        self.assertIn("low-confidence-topic", v["review_reasons"])

    def test_missing_confidence_queued(self):
        a = answers()
        a["kind"] = "code"
        v = enrich.assess(a, "internal", 0.55, 0.5)
        self.assertIn("no-confidence-kind", v["review_reasons"])

    def test_sensitivity_never_lowered_and_raise_queued(self):
        v = enrich.assess(answers(sens="public"), "internal", 0.55, 0.5)
        self.assertEqual(v["sensitivity_effective"], "internal")
        self.assertEqual(v["review_reasons"], [])
        v = enrich.assess(answers(sens="sensitive", secret=0.9), "shareable", 0.55, 0.5)
        self.assertEqual(v["sensitivity_effective"], "sensitive")
        self.assertIn("sensitivity-raise:public->sensitive", v["review_reasons"])
        self.assertIn("secret-like", v["review_reasons"])

    def test_probabilities_shape_parsed(self):
        a = answers()
        a["topic"] = {"probabilities": {"media": 0.2, "health": 0.7}}
        v = enrich.assess(a, "internal", 0.55, 0.5)
        self.assertEqual(v["topic"], "health")
        self.assertEqual(v["confidences"]["topic"], 0.7)


class _Resp(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


class BatchOracle(unittest.TestCase):
    def test_submit_retrieve_maps_by_hash_and_isolates_errors(self):
        rows = [
            {"content_hash": "h1", "text": "a"},
            {"content_hash": "h2", "text": "b"},
        ]
        calls = []

        def opener(req, timeout=60):
            calls.append(req.full_url)
            if req.full_url.endswith("/batch/submit"):
                body = json.loads(req.data)
                self.assertEqual(len(body["items"]), 2)
                self.assertTrue(all(i["kind"] == "decision" for i in body["items"]))
                return _Resp(json.dumps({"job_id": "b1"}).encode())
            results = {
                enrich.job_id("h1"): {"answers": answers()},
                enrich.job_id("h2"): {"error": "provider down"},
            }
            return _Resp(json.dumps({"state": "done", "results": results}).encode())

        out = enrich.router_batch_classify(
            "https://router.example", "tok", rows, opener=opener, sleep=lambda s: None
        )
        self.assertEqual(out["h1"]["kind"]["choice"], "code")
        self.assertEqual(out["h2"], {"error": "provider down"})
        self.assertEqual(len(calls), 2)


if __name__ == "__main__":
    unittest.main()


class StateBoundOracle(unittest.TestCase):
    def test_short_text_unchanged(self):
        self.assertEqual(enrich.state_text("abc"), "abc")
        self.assertEqual(enrich.state_text(None), "")

    def test_oversized_bounded_head_and_tail(self):
        t = "H" * 5000 + "M" * 10000 + "T" * 5000
        out = enrich.state_text(t)
        self.assertLessEqual(len(out), enrich.MAX_STATE_CHARS)
        self.assertTrue(out.startswith("H"))
        self.assertTrue(out.endswith("T"))

    def test_estimate_caps_at_bounded_state(self):
        big = enrich.est_neurons(enrich.est_tokens("x" * 100_000))
        at_cap = enrich.est_neurons(enrich.est_tokens("x" * enrich.MAX_STATE_CHARS))
        self.assertEqual(big, at_cap)
