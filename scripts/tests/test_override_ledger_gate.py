import sys, unittest

sys.path.insert(0, "scripts")
from override_ledger_gate import Entry, pre_switch, post_switch, validate

E = lambda **k: Entry(
    **{
        **dict(entry_id="o1", target="unit:foo", reason="fix", issue="#1", probe="p"),
        **k,
    }
)


class T(unittest.TestCase):
    def test_hold_on_silent_revert(self):
        self.assertEqual(pre_switch([E()], set())[0], "hold")

    def test_switch_when_expressed(self):
        self.assertEqual(pre_switch([E()], {"unit:foo"})[0], "switch")

    def test_switch_when_reapplied(self):
        self.assertEqual(
            pre_switch([E(reapplied_by_candidate=True)], set())[0], "switch"
        )

    def test_malformed_fails_closed(self):
        self.assertEqual(pre_switch([E(probe="")], {"unit:foo"})[0], "hold")

    def test_validate(self):
        self.assertTrue(validate(E(reason="")))

    def test_probe_closes(self):
        self.assertTrue(post_switch([E()], {"o1": True})["o1"].startswith("close"))

    def test_missing_probe_never_closes(self):
        self.assertTrue(post_switch([E()], {})["o1"].startswith("keep"))

    def test_escalate_after_three(self):
        self.assertTrue(
            post_switch([E(cycles_open=2)], {"o1": False})["o1"].startswith("escalate")
        )


if __name__ == "__main__":
    unittest.main()
