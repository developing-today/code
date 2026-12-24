import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from otel_otlp_exporter_guard import validate_exporter

MB = 1024 * 1024


def cfg(**kw):
    c = {
        "endpoint": "https://collector.example.com:4317",
        "tls": {},
        "sending_queue": {
            "queue_size": 100,
            "avg_item_bytes": 1024,
            "num_consumers": 4,
        },
    }
    c.update(kw)
    return c


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_exporter(cfg(), 512 * MB), [])

    def test_insecure_remote_rejected(self):
        e = validate_exporter(cfg(tls={"insecure": True}), 512 * MB)
        self.assertTrue(any("non-loopback" in x for x in e))

    def test_insecure_loopback_ok(self):
        c = cfg(endpoint="http://127.0.0.1:4317", tls={"insecure": True})
        self.assertEqual(validate_exporter(c, 512 * MB), [])

    def test_insecure_localhost_ok(self):
        c = cfg(endpoint="localhost:4317", tls={"insecure": True})
        self.assertEqual(validate_exporter(c, 512 * MB), [])

    def test_skip_verify_remote_rejected(self):
        e = validate_exporter(cfg(tls={"insecure_skip_verify": True}), 512 * MB)
        self.assertTrue(e)

    def test_queue_over_memory_budget(self):
        c = cfg(
            sending_queue={
                "queue_size": 100000,
                "avg_item_bytes": 65536,
                "num_consumers": 4,
            }
        )
        e = validate_exporter(c, 512 * MB)
        self.assertTrue(any("exceeds" in x for x in e))

    def test_queue_size_required(self):
        c = cfg(sending_queue={"num_consumers": 4})
        self.assertTrue(any("queue_size" in x for x in validate_exporter(c, 512 * MB)))

    def test_consumers_bounded(self):
        c = cfg(sending_queue={"queue_size": 10, "num_consumers": 0})
        self.assertTrue(validate_exporter(c, 512 * MB))
        c = cfg(sending_queue={"queue_size": 10, "num_consumers": 1000})
        self.assertTrue(validate_exporter(c, 512 * MB))


if __name__ == "__main__":
    unittest.main()
