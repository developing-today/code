import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_ottl_error_mode_audit import audit_config


def cfg(proc):
    return {"processors": {"transform": proc}}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_config(cfg({"error_mode": "ignore"})), [])

    def test_missing_mode(self):
        self.assertIn("transform:error-mode-not-explicit", audit_config(cfg({})))

    def test_unknown_mode(self):
        self.assertIn(
            "transform:unknown-error-mode:explode",
            audit_config(cfg({"error_mode": "explode"})),
        )

    def test_silent_unjustified(self):
        self.assertIn(
            "transform:silent-error-mode-unjustified",
            audit_config(cfg({"error_mode": "silent"})),
        )

    def test_silent_justified(self):
        self.assertEqual(
            audit_config(
                cfg({"error_mode": "silent", "error_mode_reason": "best-effort"})
            ),
            [],
        )

    def test_cross_context(self):
        f = audit_config(
            cfg(
                {
                    "error_mode": "ignore",
                    "log_statements": [
                        {
                            "context": "log",
                            "statements": ['set(log.attributes["a"], span.name)'],
                        }
                    ],
                }
            )
        )
        self.assertIn("transform:log-statement-reads-span", f)

    def test_resource_readable_from_span(self):
        f = audit_config(
            cfg(
                {
                    "error_mode": "propagate",
                    "span_statements": [
                        {
                            "context": "span",
                            "statements": [
                                'set(span.attributes["a"], resource.attributes["b"])'
                            ],
                        }
                    ],
                }
            )
        )
        self.assertEqual(f, [])

    def test_non_transform_ignored(self):
        self.assertEqual(audit_config({"processors": {"batch": {}}}), [])


if __name__ == "__main__":
    unittest.main()
