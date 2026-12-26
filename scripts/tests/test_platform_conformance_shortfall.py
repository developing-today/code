import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from platform_conformance_shortfall import (
    NEGATIVE_PROBES,
    SUITES,
    change_notice_findings,
    conforms,
    diff_platforms,
    probe_findings,
    shortfall_rows,
    suite_findings,
)


def full():
    return {s: {"status": "pass", "evidence": "run-1"} for s in SUITES}


class T(unittest.TestCase):
    def test_all_six_suites_with_evidence_conform(self):
        self.assertEqual(len(SUITES), 6)
        self.assertTrue(conforms(full()))

    def test_missing_suite_is_shortfall_not_pass(self):
        results = full()
        del results["three_clock_replay"]
        self.assertFalse(conforms(results))
        self.assertIn("suite_missing:three_clock_replay", suite_findings(results))

    def test_pass_without_evidence_is_shortfall(self):
        results = full()
        results["dry_run_diff"] = {"status": "pass", "evidence": " "}
        self.assertIn(
            "suite_pass_without_evidence:dry_run_diff", suite_findings(results)
        )

    def test_negative_probes_must_be_refused(self):
        self.assertEqual(probe_findings({p: "refused" for p in NEGATIVE_PROBES}), ())
        findings = probe_findings({"cwe22_path_traversal": "allowed"})
        self.assertTrue(any("probe_not_refused" in f for f in findings))
        self.assertTrue(any("probe_missing:ssrf" in f for f in findings))

    def test_shortfall_matrix_names_missing_capabilities(self):
        rows = shortfall_rows(
            [
                {
                    "name": "notes",
                    "platform": "web",
                    "required": ["storage", "sync"],
                    "available": ["storage"],
                    "suites": full(),
                },
                {
                    "name": "notes",
                    "platform": "stdio",
                    "required": ["storage"],
                    "available": ["storage"],
                    "suites": full(),
                },
            ]
        )
        self.assertEqual(rows[0]["platform"], "stdio")
        self.assertTrue(rows[0]["conforms"])
        self.assertEqual(rows[1]["missing_capabilities"], ("sync",))
        self.assertFalse(rows[1]["conforms"])

    def test_diff_is_dry_run_and_never_mutates(self):
        before = {"capabilities": ["storage", "sync"]}
        after = {"capabilities": ["storage", "share"]}
        snapshot = copy.deepcopy((before, after))
        diff = diff_platforms(before, after)
        self.assertEqual((before, after), snapshot)
        self.assertEqual(diff["removed_capabilities"], ("sync",))
        self.assertEqual(diff["added_capabilities"], ("share",))
        self.assertTrue(diff["dry_run"])

    def test_capability_removal_requires_change_notice(self):
        diff = diff_platforms({"capabilities": ["sync"]}, {"capabilities": []})
        self.assertTrue(diff["change_notice_required"])
        self.assertTrue(change_notice_findings(diff))
        self.assertEqual(change_notice_findings(diff, "sync removed"), ())


if __name__ == "__main__":
    unittest.main()
