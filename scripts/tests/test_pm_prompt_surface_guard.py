import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_prompt_surface_guard import evaluate

OK = {
    "widget_scopes": [
        "section",
        "page",
        "pm-stack",
        "generic-agent",
        "specialized-variant",
    ],
    "target_selector": True,
    "async": True,
    "checkable_id": True,
    "second_queue_invented": False,
    "decision_variant": True,
    "not_confident_allowed": True,
    "defaults_overridable": True,
    "chat_or_decision_before_core": False,
    "epic_closed_on_subtasks": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_target(self):
        self.assertIn("no-target-selector", evaluate(dict(OK, target_selector=False)))

    def test_async(self):
        self.assertIn(
            "async-without-checkable-id", evaluate(dict(OK, checkable_id=False))
        )

    def test_queue(self):
        self.assertIn(
            "second-queue-invented", evaluate(dict(OK, second_queue_invented=True))
        )

    def test_decision(self):
        self.assertIn(
            "decision-variant-without-not-confident",
            evaluate(dict(OK, not_confident_allowed=False)),
        )

    def test_defaults(self):
        self.assertIn(
            "chat-defaults-not-overridable",
            evaluate(dict(OK, defaults_overridable=False)),
        )

    def test_order(self):
        self.assertIn(
            "chat-or-decision-before-core-slice",
            evaluate(dict(OK, chat_or_decision_before_core=True)),
        )

    def test_epic(self):
        self.assertIn(
            "epic-closed-on-subtask-completion",
            evaluate(dict(OK, epic_closed_on_subtasks=True)),
        )


if __name__ == "__main__":
    unittest.main()
