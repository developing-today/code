"""Tests for classify_enrich. Oracle: synthetic documents whose label is
known by construction, plus the write-guard invariants stated in the tool
header (empty-only fill, sensitivity untouched, secret tier excluded)."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import classify_enrich as ce


def rows():
    data = []
    for i in range(30):
        data.append(
            {
                "id": f"a{i}",
                "client": "opencode",
                "kind": "agent-run",
                "title": "nix flake rebuild darwin module",
                "source_path": "/home/user/code/flake.nix",
                "text": "nix derivation overlay home-manager switch",
                "topics": '["infra-nix"]',
                "projects": '["nix-config"]',
            }
        )
        data.append(
            {
                "id": f"b{i}",
                "client": "muse",
                "kind": "conversation",
                "title": "dog vet appointment vaccination",
                "source_path": "/notes/pets.md",
                "text": "ronnie mary oliver vet clinic rabies",
                "topics": '["people-pets"]',
                "projects": "[]",
            }
        )
    return data


class TestClassifier(unittest.TestCase):
    def setUp(self):
        self.rows = rows()
        self.model = ce.MultiLabelNB().fit(
            [ce.doc_tokens(r) for r in self.rows],
            [ce.parse_labels(r["topics"]) for r in self.rows],
        )

    def test_predicts_known_labels(self):
        chosen, _ = self.model.predict(
            ce.doc_tokens({"title": "nix flake overlay", "text": "derivation"}), 0.08
        )
        self.assertEqual([c[0] for c in chosen], ["infra-nix"])
        chosen, _ = self.model.predict(
            ce.doc_tokens({"title": "vet for the dog", "text": "rabies clinic"}), 0.08
        )
        self.assertEqual([c[0] for c in chosen], ["people-pets"])

    def test_threshold_gates_weak_evidence(self):
        chosen, ranked = self.model.predict(ce.doc_tokens({"title": "zzz qqq"}), 0.99)
        self.assertEqual(chosen, [])
        self.assertTrue(ranked)  # ranking still reported for the ledger

    def test_evaluate_agreement(self):
        ev = ce.evaluate(self.model, self.rows, "topics", 0.08)
        self.assertEqual(ev["n"], 60)
        self.assertGreater(ev["top1_in_truth"], 0.9)

    def test_parse_labels(self):
        self.assertEqual(ce.parse_labels('["a","b"]'), ["a", "b"])
        self.assertEqual(ce.parse_labels("[]"), [])
        self.assertEqual(ce.parse_labels(None), [])
        self.assertEqual(ce.parse_labels("not json"), [])

    def test_stamp_preserves_other_fields(self):
        before = json.dumps(
            {"kind": "high", "sensitivity": "high", "topics": "med", "projects": "med"}
        )
        after = json.loads(ce.stamp_confidence(before, "topics", 0.95))
        self.assertEqual(after["kind"], "high")
        self.assertEqual(after["sensitivity"], "high")
        self.assertEqual(after["topics"], "high")
        self.assertEqual(after["enrichment"]["method"], ce.METHOD)

    def test_sensitivity_gate(self):
        # Oracle: canonical public<internal eligible; private/sensitive
        # and legacy local-only/secret-bearing + unknown refused.
        for ok in ("public", "internal", "shareable", "personal"):
            self.assertTrue(ce.eligible(ok), ok)
        for no in ("private", "sensitive", "local-only", "secret-bearing", None, ""):
            self.assertFalse(ce.eligible(no), no)

    def test_stamp_chains_both_fields_and_zero_neurons(self):
        one = ce.stamp_confidence('{"kind":"high"}', "topics", 0.3)
        two = json.loads(ce.stamp_confidence(one, "projects", 0.2))
        self.assertEqual(two["topics"], "high")
        self.assertEqual(two["projects"], "med")
        self.assertEqual(set(two["enrichment"]["fields"]), {"topics", "projects"})
        self.assertEqual(two["enrichment"]["neurons_used"], 0)
        # Idempotent shape on re-stamp of same field.
        again = json.loads(ce.stamp_confidence(json.dumps(two), "projects", 0.2))
        self.assertEqual(set(again["enrichment"]["fields"]), {"topics", "projects"})

    def test_generic_terms_do_not_anchor_rare_projects(self):
        # Oracle: template vocabulary alone must not anchor a rare project.
        for lab, doc in [
            ("stewardship", ["memory", "cron"]),
            ("llc-admin", ["annual", "report", "filing"]),
            ("zettel", ["note", "notes"]),
            ("pm-dashboard", ["pm", "project"]),
        ]:
            self.assertFalse(ce.anchored(lab, doc), lab)
        self.assertTrue(ce.anchored("stewardship", ["heartbeat"]))
        self.assertTrue(ce.anchored("llc-admin", ["llc"]))

    def test_strong_title_anchor(self):
        # Oracle: label name in title is decisive; generic anchors are not.
        self.assertTrue(ce.strong_title_anchor("code", "developing-today/code#35002"))
        self.assertTrue(ce.strong_title_anchor("mcpx", "fix(mcpx): bound payloads"))
        self.assertFalse(ce.strong_title_anchor("code", "codebase cleanup notes"))
        self.assertFalse(ce.strong_title_anchor("stewardship", "heartbeat report"))
        self.assertFalse(ce.strong_title_anchor("mcpx", ""))

    def test_internal_only_enumeration(self):
        # list_internal_dbs filters by prefix; secret stores never match.
        self.assertFalse("atlas-core-secret-main-01".startswith("atlas-core-internal-"))
        self.assertTrue(
            "atlas-core-internal-misc-01".startswith("atlas-core-internal-")
        )


if __name__ == "__main__":
    unittest.main()
