"""Oracles for tagging.py (#37138 tagging-loop scheduling lane).

- sensitivity oracle: only shareable/personal (public/internal)
  ever lease hosted; local-only/secret-bearing/private/sensitive/
  unknown are refused and counted.
- idempotency oracle: job_id is a pure function of content + task +
  prompt version + intended model + schema hash.
- cap oracle: selection never exceeds job/neuron/usd caps and is a
  prefix of lease order (resumable, no cherry-picking).
- stamp oracle: answers validate against the closed topic/tag
  vocabularies, tags dedupe, low-probability extra tags drop.
- spot-check oracle: quality metrics count only valid stamps.
"""

import json
import unittest

import tagging


def row(sensitivity, chars=2000, h="h"):
    return {"content_hash": h, "sensitivity": sensitivity, "text": "x" * chars}


class SensitivityOracle(unittest.TestCase):
    def test_only_shareable_personal_selected(self):
        rows = [
            row(s, h=s or "none")
            for s in (
                "shareable",
                "personal",
                "public",
                "internal",
                "local-only",
                "secret-bearing",
                "private",
                "sensitive",
                "excluded_personal_life",
                None,
                "",
            )
        ]
        pick = tagging.select_within_caps(rows, 100, 100000, 0)
        self.assertEqual(
            [r["sensitivity"] for r in pick["selected"]],
            ["shareable", "personal", "public", "internal"],
        )
        self.assertEqual(pick["refused_sensitive"], 7)


class IdempotencyOracle(unittest.TestCase):
    def test_job_id_stable_and_version_keyed(self):
        self.assertEqual(tagging.job_id("abc"), tagging.job_id("abc"))
        self.assertNotEqual(tagging.job_id("abc"), tagging.job_id("abd"))
        # Schema hash covers prompt version + intended model, so a
        # prompt/model bump re-tags under a new stamp.
        import hashlib

        other = hashlib.sha256(
            json.dumps(
                {
                    "prompt": "tagging-v2",
                    "model": tagging.INTENDED_MODEL,
                    "questions": tagging.QUESTIONS,
                },
                sort_keys=True,
            ).encode()
        ).hexdigest()[:16]
        self.assertNotEqual(other, tagging.SCHEMA_HASH)
        self.assertEqual(len(tagging.SCHEMA_HASH), 16)


class CapOracle(unittest.TestCase):
    def test_neuron_cap_binds_and_prefix_holds(self):
        rows = [row("personal", 4000, h=f"h{i}") for i in range(50)]
        pick = tagging.select_within_caps(rows, 50, 20.0, 0)
        self.assertLessEqual(pick["est_neurons"], 20.0)
        self.assertGreater(pick["skipped_cap"], 0)
        self.assertEqual(
            [r["content_hash"] for r in pick["selected"]],
            [f"h{i}" for i in range(len(pick["selected"]))],
        )

    def test_job_and_usd_caps_bind(self):
        rows = [row("personal", 4000, h=f"h{i}") for i in range(50)]
        self.assertEqual(
            len(tagging.select_within_caps(rows, 3, 100000, 0)["selected"]), 3
        )
        pick = tagging.select_within_caps(rows, 50, 100000, 0.0001)
        self.assertLessEqual(pick["est_usd_list"], 0.0001)

    def test_estimates_positive_and_monotone(self):
        self.assertGreater(tagging.est_neurons("x" * 100), 0)
        self.assertGreater(
            tagging.est_neurons("x" * 100000), tagging.est_neurons("x" * 100)
        )


class StampOracle(unittest.TestCase):
    def test_clef_shape_parses_dedupes_and_floors(self):
        answers = {
            "topic": {
                "type": "choice",
                "choice": "fleet-repos",
                "probabilities": {"fleet-repos": 0.7},
                "confidence": 0.5,
            },
            "primary_tag": {"choice": "rust", "probabilities": {"rust": 0.98}},
            "secondary_tag": {"choice": "rust", "probabilities": {"rust": 0.9}},
            "tertiary_tag": {
                "choice": "cloudflare",
                "probabilities": {"cloudflare": 0.05},
            },
        }
        stamp = tagging.parse_answers(answers)
        self.assertEqual(stamp["topic"], "fleet-repos")
        self.assertEqual(stamp["tags"], ["rust"])
        self.assertEqual(stamp["topic_confidence"], 0.7)

    def test_router_chat_shape_and_none(self):
        stamp = tagging.parse_answers(
            {
                "topic": {"choice": "cloudflare", "probability": 0.8},
                "primary_tag": {"choice": "cloudflare", "probability": 0.9},
                "secondary_tag": {"choice": "none", "probability": 0.9},
                "tertiary_tag": "none",
            }
        )
        self.assertEqual(stamp["tags"], ["cloudflare"])

    def test_topic_derived_from_primary_tag(self):
        stamp = tagging.parse_answers(
            {
                "primary_tag": {"choice": "nix", "probabilities": {"nix": 0.8}},
                "secondary_tag": {"choice": "none", "probabilities": {"none": 0.9}},
            }
        )
        self.assertEqual(stamp["topic"], "infra-nix")
        self.assertEqual(stamp["topic_source"], "tag-taxonomy")
        self.assertEqual(stamp["topic_confidence"], 0.8)

    def test_invalid_vocabulary_refused(self):
        self.assertIsNone(
            tagging.parse_answers(
                {"topic": {"choice": "misc"}, "primary_tag": {"choice": "nope"}}
            )
        )
        self.assertIsNone(tagging.parse_answers(None))


class SpotCheckOracle(unittest.TestCase):
    def test_metrics_count_valid_only(self):
        rows = [
            json.dumps(
                {"topic": "misc", "tags": ["rust", "bogus"], "topic_confidence": 0.1}
            ),
            json.dumps({"topic": "cloudflare", "tags": [], "topic_confidence": 0.9}),
            "not json",
        ]
        m = tagging.summarize_spotcheck(rows)
        self.assertEqual(m["sampled"], 3)
        self.assertEqual(m["valid"], 2)
        self.assertEqual(m["empty_tags"], 1)
        self.assertEqual(m["low_topic_confidence"], 1)
        self.assertEqual(m["tags"], {"rust": 1})


if __name__ == "__main__":
    unittest.main()
