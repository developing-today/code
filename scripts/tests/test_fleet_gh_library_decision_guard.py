import sys, unittest

sys.path.insert(0, "scripts")
from fleet_gh_library_decision_guard import validate, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(_good()), [])

    def test_no_outcome(self):
        d = _good()
        d["outcome"] = None
        self.assertTrue(any("outcome" in f for f in validate(d)))

    def test_too_early(self):
        d = _good()
        d["steps_2_1_2_2_landed"] = False
        self.assertTrue(any("before steps" in f for f in validate(d)))

    def test_build_needs_consumers(self):
        d = _good()
        d["outcome"] = "build-library"
        f = validate(d)
        self.assertTrue(any("consumer set" in x for x in f))
        self.assertTrue(any("without a crate" in x for x in f))

    def test_build_good(self):
        d = _good()
        d.update(
            outcome="build-library",
            consumers=["fleet-queue"],
            crate="fleet-gh",
            linked_domains=["fleet-queue"],
        )
        self.assertEqual(validate(d), [])

    def test_verb_needs_evidence(self):
        d = _good()
        d["sufficiency_evidence"] = None
        self.assertTrue(any("without evidence" in f for f in validate(d)))

    def test_unmet_need(self):
        d = _good()
        d["unmet_consumer_need"] = "in-process rotation"
        self.assertTrue(any("unmet consumer" in f for f in validate(d)))

    def test_record_and_regression(self):
        d = _good()
        d["recorded_on_parent"] = False
        d["raw_gh_regressions"] = ["x"]
        f = validate(d)
        self.assertEqual(len(f), 2)
