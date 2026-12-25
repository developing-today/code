import copy, sys, unittest

sys.path.insert(0, "scripts")
from unowned_pr_batch_completeness_guard import validate, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(_good()), [])

    def test_empty(self):
        self.assertTrue(validate({}))

    def test_duplicate(self):
        b = _good()
        b["prs"].append(dict(b["prs"][0]))
        b["outcome_counts"]["close"] = 2
        self.assertTrue(any("more than once" in f for f in validate(b)))

    def test_no_disposition(self):
        b = _good()
        b["prs"][0]["disposition"] = None
        self.assertTrue(any("no valid disposition" in f for f in validate(b)))

    def test_close_no_reason(self):
        b = _good()
        b["prs"][0]["reason"] = ""
        self.assertTrue(any("without a reason" in f for f in validate(b)))

    def test_route_no_follow_on(self):
        b = _good()
        b["prs"][1]["follow_on"] = None
        self.assertTrue(any("follow-on" in f for f in validate(b)))

    def test_missing_triage_task(self):
        b = _good()
        del b["triage_tasks"]["opencode"]
        self.assertTrue(any("no triage task" in f for f in validate(b)))

    def test_counts_and_done(self):
        b = _good()
        b["outcome_counts"]["close"] = 5
        b["done_from_triage"] = 1
        f = validate(b)
        self.assertTrue(any("do not sum" in x for x in f))
        self.assertTrue(any("triage counted" in x for x in f))

    def test_family_single_member(self):
        b = _good()
        b["prs"] = b["prs"][:3]
        b["outcome_counts"] = {"close": 1, "route-to-fix": 1, "hold-duplicate-pair": 1}
        self.assertTrue(any("only one member" in f for f in validate(b)))
