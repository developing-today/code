import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import moderation_review_queue as mq  # noqa: E402


def seeded():
    queue = mq.ReviewQueue()
    queue.enqueue("r1", "id://w/post/1", "spam", "rep-a", priority=1)
    queue.enqueue("r2", "id://w/post/2", "abuse", "rep-b", priority=5)
    return queue


class ModerationReviewQueueTest(unittest.TestCase):
    def test_claim_order_priority_then_age(self):
        queue = seeded()
        self.assertEqual(queue.claim_next("mod-a")["id"], "r2")
        self.assertEqual(queue.claim_next("mod-a")["id"], "r1")
        self.assertIsNone(queue.claim_next("mod-a"))

    def test_duplicate_active_item_rejected(self):
        queue = seeded()
        with self.assertRaises(mq.QueueError):
            queue.enqueue("r3", "id://w/post/1", "spam", "rep-c")
        queue.claim_next("mod-a")
        queue.claim_next("mod-a")
        queue.decide("r1", "mod-a", "dismiss", "not spam")
        queue.enqueue("r3", "id://w/post/1", "spam", "rep-c")

    def test_decide_guards(self):
        queue = seeded()
        with self.assertRaises(mq.QueueError):
            queue.decide("r1", "mod-a", "hide", "reason")
        queue.claim_next("mod-a")  # r2
        with self.assertRaises(mq.QueueError):
            queue.decide("r2", "mod-b", "hide", "reason")
        with self.assertRaises(mq.QueueError):
            queue.decide("r2", "mod-a", "ban", "reason")
        with self.assertRaises(mq.QueueError):
            queue.decide("r2", "mod-a", "hide", "  ")
        item = queue.decide("r2", "mod-a", "blur", "graphic media")
        self.assertEqual(item["state"], "actioned")

    def test_appeal_overturn_restores_allow(self):
        queue = seeded()
        queue.claim_next("mod-a")
        queue.decide("r2", "mod-a", "hide", "harassment")
        queue.appeal("r2", "author", "quoted for reporting")
        item = queue.resolve_appeal("r2", "mod-b", uphold=False,
                                    reason="context verified")
        self.assertEqual(item["state"], "overturned")
        self.assertEqual(item["action"], "allow")

    def test_appeal_upheld_and_resolver_separation(self):
        queue = seeded()
        queue.claim_next("mod-a")
        queue.decide("r2", "mod-a", "hide", "harassment")
        queue.appeal("r2", "author", "please recheck")
        with self.assertRaises(mq.QueueError):
            queue.resolve_appeal("r2", "mod-a", uphold=True, reason="same")
        item = queue.resolve_appeal("r2", "mod-b", uphold=True,
                                    reason="direct threats confirmed")
        self.assertEqual(item["state"], "upheld")
        self.assertEqual(item["action"], "hide")

    def test_appeal_requires_actioned_state_and_grounds(self):
        queue = seeded()
        with self.assertRaises(mq.QueueError):
            queue.appeal("r1", "author", "grounds")
        queue.claim_next("mod-a")
        queue.decide("r2", "mod-a", "warn", "borderline")
        with self.assertRaises(mq.QueueError):
            queue.appeal("r2", "author", "")

    def test_transparency_feed_append_only(self):
        queue = seeded()
        queue.claim_next("mod-a")
        queue.decide("r2", "mod-a", "collapse", "low quality")
        feed = queue.transparency_feed()
        self.assertEqual([e["event"] for e in feed],
                         ["enqueued", "enqueued", "claimed", "decided"])
        self.assertEqual([e["seq"] for e in feed], [1, 2, 3, 4])
        self.assertEqual(queue.transparency_feed(since_seq=3),
                         feed[3:])
        self.assertEqual(queue.counts(), {"queued": 1, "actioned": 1})


if __name__ == "__main__":
    unittest.main()
