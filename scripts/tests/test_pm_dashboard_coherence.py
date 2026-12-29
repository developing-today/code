import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pm_dashboard_coherence import evaluate_dashboard, example_snapshot


class T(unittest.TestCase):
    def setUp(self):
        self.s = example_snapshot()

    def test_coherent_snapshot_passes(self):
        self.assertEqual(evaluate_dashboard(self.s), (True, []))

    def test_attention_zero_vs_source_eleven(self):
        self.s["attention"].update(shown_needs_drew=0, source_needs_drew=11)
        ok, f = evaluate_dashboard(self.s)
        self.assertFalse(ok)
        self.assertTrue(any("dishonesty" in x for x in f))

    def test_rejected_source_without_banner(self):
        self.s["attention"].update(source_rejected=True, banner=False)
        ok, f = evaluate_dashboard(self.s)
        self.assertFalse(ok)

    def test_false_never_published_footer(self):
        self.s["publisher_footer"]["claims_never_published"] = True
        ok, f = evaluate_dashboard(self.s)
        self.assertFalse(ok)

    def test_done_board_is_completion_log(self):
        self.s["board"].update(total_cards=107, done_cards=95)
        ok, f = evaluate_dashboard(self.s)
        self.assertFalse(ok)

    def test_fixture_badges_and_area_gaps(self):
        self.s["fixture_states_wear_live_badges"] = True
        self.s["pool"]["items_without_area"] = 17
        ok, f = evaluate_dashboard(self.s)
        self.assertEqual(len(f), 2)

    def test_multiple_urls_and_readonly_refused(self):
        self.s["entry_urls"].append("https://other/")
        self.s["triage_actions"] = False
        ok, f = evaluate_dashboard(self.s)
        self.assertEqual(len(f), 2)


if __name__ == "__main__":
    unittest.main()
