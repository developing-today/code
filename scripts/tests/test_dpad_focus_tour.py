import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from dpad_focus_tour import *


def grid():
    return [
        Control("a", 0, 0, 100, 50, "A", "A fallback", "act-a"),
        Control("b", 200, 0, 100, 50, "B", "B fallback"),
        Control("c", 0, 100, 100, 50, "C", "C fallback", "act-c"),
        Control("d", 200, 100, 100, 50, "D", "D fallback"),
    ]


class T(unittest.TestCase):
    def test_validate_requires_label_and_fallback(self):
        bad = [Control("x", 0, 0, 10, 10, "", "")]
        problems = validate_controls(bad)
        self.assertEqual(len(problems), 2)
        self.assertEqual(validate_controls(grid()), [])

    def test_directional_moves(self):
        g = grid()
        self.assertEqual(move(g, "a", "right"), "b")
        self.assertEqual(move(g, "a", "down"), "c")
        self.assertEqual(move(g, "d", "up"), "b")
        self.assertEqual(move(g, "d", "left"), "c")

    def test_move_stays_at_edge(self):
        g = grid()
        self.assertEqual(move(g, "a", "left"), "a")
        self.assertEqual(move(g, "a", "up"), "a")

    def test_tour_reaches_every_control(self):
        tour = focus_tour(grid(), "a")
        self.assertTrue(tour["complete"])
        self.assertEqual(tour["unreachable"], [])
        self.assertEqual(tour["paths"]["d"], ["down", "right"])

    def test_tour_reports_unreachable(self):
        # A control exactly overlapping the start centre is unreachable:
        # no direction has a strictly positive primary-axis delta to it.
        controls = grid() + [Control("ghost", 0, 0, 100, 50, "G", "G fallback")]
        tour = focus_tour(controls, "b")
        self.assertIn("ghost", tour["unreachable"])
        self.assertFalse(tour["complete"])

    def test_shared_screen_read_only_and_back(self):
        s = PresenterSession(grid(), "a")
        self.assertEqual(s.select()["result"], "refused")
        s2 = PresenterSession(grid(), "a", authorized_actions=frozenset({"act-a"}))
        self.assertEqual(s2.select()["result"], "activated")
        s.navigate("right")
        self.assertEqual(s.focus_id, "b")
        self.assertEqual(s.select()["result"], "informational")
        self.assertEqual(s.back(), "back")
        self.assertEqual(s.focus_id, "a")
        self.assertEqual(s.back(), "at-root")

    def test_nested_projection_detaches_and_redacts_reserved_fields(self):
        card = {
            "title": "Train",
            "items": [
                {"label": "Public departure", "voter_identity": "private"},
                {"account_list": ["private"], "details": {"label": "Platform"}},
            ],
            "session_token": "private",
            "Private_Search_History": ["private"],
        }
        payload = {"card": card, "private_search_history": ["private"]}
        out = project_payload(payload, frozenset({"card", "private_search_history"}))
        self.assertEqual(
            out,
            {
                "card": {
                    "title": "Train",
                    "items": [
                        {"label": "Public departure"},
                        {"details": {"label": "Platform"}},
                    ],
                }
            },
        )
        card["items"][0]["label"] = "modified"
        card["items"].append({"voter_identity": "late"})
        self.assertEqual(out["card"]["items"][0]["label"], "Public departure")
        self.assertEqual(len(out["card"]["items"]), 2)

    def test_projection_bounded_invalid_values(self):
        cycle = []
        cycle.append(cycle)
        projected = project_payload(
            {"cycle": cycle, "object": object()}, frozenset({"cycle", "object"})
        )
        self.assertIsNone(projected["object"])
        node = projected["cycle"]
        for _ in range(32):
            node = node[0]
        self.assertIsNone(node)

    def test_projection_never_leaks_private(self):
        payload = {
            "title": "Poll",
            "voter_identity": "v1",
            "private_search_history": ["x"],
            "extra": 1,
        }
        out = project_payload(payload, frozenset({"title", "voter_identity", "extra"}))
        self.assertEqual(out, {"title": "Poll", "extra": 1})


if __name__ == "__main__":
    unittest.main()
