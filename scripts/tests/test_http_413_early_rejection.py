import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from http_413_early_rejection import *

EP = {"max_body_bytes": 1024, "streaming": True}

class T(unittest.TestCase):
    def test_early_reject_on_content_length(self):
        self.assertEqual(decide(EP, {"Content-Length": "2048"}),
                         ("reject_early", 413))
        self.assertEqual(decide(EP, {"Content-Length": "1024"}),
                         ("accept", None))

    def test_streaming_abort_at_cap(self):
        self.assertEqual(decide(EP, {}, bytes_seen=1025),
                         ("abort_stream", 413))
        self.assertEqual(decide(EP, {}, bytes_seen=1024),
                         ("accept", None))

    def test_411_only_when_required(self):
        self.assertEqual(decide(EP, {}), ("accept", None))
        ep = dict(EP, requires_content_length=True)
        self.assertEqual(decide(ep, {}), ("length_required", 411))

    def test_bad_content_length(self):
        self.assertEqual(decide(EP, {"Content-Length": "abc"}),
                         ("reject_early", 400))
        self.assertEqual(decide(EP, {"Content-Length": "-5"}),
                         ("reject_early", 400))

    def test_retry_after_discipline(self):
        self.assertTrue(validate_rejection(
            413, "size_cap", {"Retry-After": "60"}))
        self.assertEqual(validate_rejection(413, "size_cap", {}), [])
        self.assertTrue(validate_rejection(413, "backpressure", {}))
        self.assertEqual(validate_rejection(
            413, "backpressure", {"Retry-After": "60"}), [])

    def test_411_reason_guard(self):
        self.assertTrue(validate_rejection(411, "size_cap", {}))
        self.assertEqual(validate_rejection(
            411, "requires_content_length", {}), [])

    def test_audit_good_endpoint(self):
        self.assertEqual(audit_endpoint(EP), [])

    def test_audit_bad_endpoint(self):
        bad = {"max_body_bytes": 0, "buffers_whole_body": True,
               "streaming": False, "retry_after_on_size_cap": True,
               "drain_body_on_reject": True}
        self.assertGreaterEqual(len(audit_endpoint(bad)), 5)

if __name__ == "__main__":
    unittest.main()
