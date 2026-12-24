import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from prompt_widget_policy import (PromptStore, PromptWidgetError,
                                  validate_submission)

BASE = {"text": "summarize today", "page": "today",
        "idempotency_key": "k1"}

class T(unittest.TestCase):
    def test_async_submission_record_shape(self):
        store = PromptStore()
        rec = store.submit(BASE, queue_item_id="q42")
        self.assertEqual(rec["status"], "queued")
        self.assertEqual(rec["queueItemId"], "q42")
        self.assertEqual(store.status(rec["id"])["status"], "queued")
    def test_double_submit_enqueues_once(self):
        store = PromptStore()
        first = store.submit(BASE, queue_item_id="q1")
        again = store.submit(BASE, queue_item_id="q2")
        self.assertEqual(first["id"], again["id"])
        self.assertEqual(again["queueItemId"], "q1")
    def test_scope_validation(self):
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "page": "settings"})
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "scope": "section"})
        ok = validate_submission({**BASE, "scope": "section",
                                  "row_id": "row-7"})
        self.assertEqual(ok["row_id"], "row-7")
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "scope": "agent"})
    def test_target_and_mode_validation(self):
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "target": "gpt-x"})
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "mode": "sync-block"})
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "mode": "sync-block",
                                 "timeout_s": 9999})
        ok = validate_submission({**BASE, "mode": "sync-block",
                                  "timeout_s": 30,
                                  "target": "pool:auto"})
        self.assertEqual(ok["mode"], "sync-block")
    def test_text_and_key_required(self):
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "text": "  "})
        with self.assertRaises(PromptWidgetError):
            validate_submission({"text": "x", "page": "today"})
        with self.assertRaises(PromptWidgetError):
            validate_submission({**BASE, "text": "x" * 9000})
    def test_async_requires_queue_item(self):
        with self.assertRaises(PromptWidgetError):
            PromptStore().submit(BASE)
    def test_status_transitions_terminal_immutable(self):
        store = PromptStore()
        rec = store.submit(BASE, queue_item_id="q1")
        store.transition(rec["id"], "running")
        self.assertEqual(store.transition(rec["id"], "done")
                         ["status"], "done")
        with self.assertRaises(PromptWidgetError):
            store.transition(rec["id"], "running")
        with self.assertRaises(PromptWidgetError):
            store.status("prompt-999")

if __name__ == "__main__":
    unittest.main()
