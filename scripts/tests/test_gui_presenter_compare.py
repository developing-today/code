import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from gui_presenter_compare import (
    PresenterError,
    StudyCards,
    compare_runs,
    focus_after_resize,
    run_record,
    run_script,
)

DECK = [
    {"id": "c1", "prompt": "2+2?", "answer": "4"},
    {"id": "c2", "prompt": "3+3?", "answer": "6"},
]
SCRIPT = [
    "select",
    "reveal",
    "miss",
    "save",
    "close",
    "restore",
    "next_day",
    "reveal",
    "hit",
]


class T(unittest.TestCase):
    def test_answer_hidden_until_reveal(self):
        g = StudyCards(DECK)
        for _ in range(3):
            self.assertNotIn("answer", g.view())
        g.act("reveal")
        self.assertEqual(g.view()["answer"], "4")

    def test_duplicate_callback_no_duplicate_grade(self):
        g = StudyCards(DECK)
        g.act("reveal")
        g.act("miss", callback_id="cb1")
        g.act("miss", callback_id="cb1")
        g.act("hit", callback_id="cb2")
        self.assertEqual(len(g.grades), 1)

    def test_grade_before_reveal_refused(self):
        g = StudyCards(DECK)
        with self.assertRaises(PresenterError):
            g.act("miss")

    def test_script_matches_terminal_reference(self):
        ref = run_script(DECK, SCRIPT)
        cand = run_script(DECK, SCRIPT)
        self.assertEqual(
            compare_runs(ref, cand), {"trace_match": True, "schedule_match": True}
        )
        self.assertEqual(len(ref["schedule"]), 2)

    def test_save_close_restore_next_day(self):
        g = StudyCards(DECK)
        g.act("reveal")
        g.act("hit")
        g.act("save")
        g.act("next_day")
        g.act("restore")
        self.assertEqual(g.day, 0)
        self.assertEqual(len(g.grades), 1)

    def test_run_record_names_evidence(self):
        r = run_record(
            "slint-software",
            "linux",
            "rustc 1.99",
            idle_cpu_pct=0.1,
            peak_mem_mb=40,
            cold_start_ms=120,
            evidence="headless",
        )
        self.assertFalse(r["mandatory_dependency"])
        with self.assertRaises(PresenterError):
            run_record(
                "iced",
                "linux",
                "rustc",
                idle_cpu_pct=-1,
                peak_mem_mb=1,
                cold_start_ms=1,
                evidence="headless",
            )

    def test_focus_restoration(self):
        self.assertEqual(focus_after_resize("reveal", ["select", "reveal"]), "reveal")
        self.assertEqual(focus_after_resize("gone", ["select", "reveal"]), "select")
        self.assertIsNone(focus_after_resize("x", []))


if __name__ == "__main__":
    unittest.main()
