import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from task_continuity import *


def state():
    return TaskState(
        selected_entity="checklist:1",
        focus_id="draft-input",
        draft="milk",
        draft_cursor=4,
        scroll_anchor="item:3",
        pending_op={"key": "op-1", "kind": "save-edit"},
    )


class T(unittest.TestCase):
    def test_posture_replay_keeps_semantic_state(self):
        trace = replay_postures(
            state(),
            [
                {"width_px": 400, "posture": "flat"},
                {"width_px": 1200, "posture": "flat"},
                {"width_px": 1200, "posture": "half-opened", "hinge": (580, 620)},
                {"width_px": 400, "posture": "flat"},
            ],
        )
        self.assertEqual([t["panes"] for t in trace], [1, 2, 2, 1])
        for t in trace:
            self.assertEqual(t["selected_entity"], "checklist:1")
            self.assertEqual(t["focus_id"], "draft-input")
            self.assertEqual(t["scroll_anchor"], "item:3")

    def test_hinge_boundary_avoids_content_under_hinge(self):
        d = layout_decision(1200, "half-opened", hinge=(580, 620))
        self.assertEqual(d["boundary_px"], 600)
        with self.assertRaises(ValueError):
            layout_decision(1200, "half-opened", hinge=(1100, 1300))

    def test_posture_unavailable_falls_back_one_pane(self):
        d = layout_decision(1600, None)
        self.assertEqual(d["panes"], 1)
        self.assertIn("fallback", d["reason"])

    def test_zoom_200_collapses_and_rtl_mirrors(self):
        self.assertEqual(layout_decision(1200, "flat", zoom_percent=200)["panes"], 1)
        d = layout_decision(1600, "flat", zoom_percent=200, rtl=True)
        self.assertEqual(d["panes"], 2)
        self.assertTrue(d["mirrored"])

    def test_restore_second_process_rechecks_access(self):
        snap = state().snapshot()
        ok = restore(snap, access_ok=True)
        self.assertEqual(ok["result"], "restored")
        self.assertEqual(ok["state"].draft, "milk")
        denied = restore(snap, access_ok=False)
        self.assertEqual(denied["result"], "refused")
        self.assertNotIn("state", denied)

    def test_pending_op_exactly_once(self):
        snap = state().snapshot()
        ledger = PendingOpLedger()
        first = restore(snap, access_ok=True)["state"]
        self.assertEqual(ledger.apply(first), "applied")
        self.assertIsNone(first.pending_op)
        replay = restore(snap, access_ok=True)["state"]
        self.assertEqual(ledger.apply(replay), "duplicate-suppressed")

    def test_windows_have_independent_ephemeral_state(self):
        ws = WindowSet()
        ws.open("w1", state())
        ws.open("w2", state())
        ws.windows["w1"].draft = "eggs"
        ws.windows["w1"].pending_op["key"] = "op-2"
        self.assertEqual(ws.windows["w2"].draft, "milk")
        self.assertEqual(ws.windows["w2"].pending_op["key"], "op-1")


if __name__ == "__main__":
    unittest.main()
