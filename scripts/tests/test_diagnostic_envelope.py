import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from diagnostic_envelope import aggregate, bucket_time, build_envelope

REC = {
    "operation_category": "sync",
    "capability_class": "store",
    "app_version": "1.2.3",
    "outcome": "ok",
    "evidence_source": "local",
}


class TestEnvelope(unittest.TestCase):
    def test_allowlist_only_and_dropped_named(self):
        env, dropped = build_envelope(
            dict(REC, resource_name="doc", payload="x", token="y")
        )
        self.assertEqual(dropped, ["payload", "resource_name", "token"])
        self.assertNotIn("doc", repr(env))

    def test_missing_field_refused(self):
        rec = dict(REC)
        del rec["outcome"]
        with self.assertRaises(ValueError):
            build_envelope(rec)

    def test_unknown_category_refused(self):
        with self.assertRaises(ValueError):
            build_envelope(dict(REC, operation_category="doc-title"))

    def test_unknown_outcome_refused(self):
        with self.assertRaises(ValueError):
            build_envelope(dict(REC, outcome="fine"))

    def test_tokenlike_value_refused(self):
        with self.assertRaises(ValueError):
            build_envelope(dict(REC, capability_class="a" * 32))

    def test_bad_version_refused(self):
        with self.assertRaises(ValueError):
            build_envelope(dict(REC, app_version="latest"))

    def test_time_bucketed_to_hour(self):
        self.assertEqual(bucket_time(3600 + 3599), 3600)
        env, _ = build_envelope(dict(REC, timestamp=7200 + 1))
        self.assertEqual(env["time_bucket"], 7200)

    def test_small_cell_suppression(self):
        envs = [dict(operation_category="sync", outcome="ok")] * 6
        envs += [dict(operation_category="auth", outcome="error")] * 2
        self.assertEqual(aggregate(envs), {("sync", "ok"): 6})


if __name__ == "__main__":
    unittest.main()
