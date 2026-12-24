import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from jaeger_v2_template import migrate_env, render_template, validate_template  # noqa: E402


class TestJaegerV2(unittest.TestCase):
    def test_template_valid(self):
        self.assertEqual(validate_template(render_template()), [])

    def test_env_interpolation_present(self):
        self.assertIn("${env:ES_SERVER_URLS}", repr(render_template()))

    def test_split_scaling(self):
        d = render_template()["deployments"]
        self.assertNotEqual(d["collector"]["replicas"], d["query"]["replicas"])
        self.assertIn(16686, d["query"]["ports"])
        self.assertIn(4317, d["collector"]["ports"])

    def test_bad_storage_rejected(self):
        with self.assertRaises(ValueError):
            render_template("oracle")

    def test_migrate_known_var(self):
        m = migrate_env({"ES_SERVER_URLS": "http://es:9200"})
        self.assertEqual(list(m["yaml_values"].values()), ["http://es:9200"])
        self.assertEqual(m["findings"], [])

    def test_migrate_removed_and_unknown(self):
        m = migrate_env({"COLLECTOR_OTLP_ENABLED": "true", "NOPE": "x"})
        self.assertEqual(len(m["findings"]), 2)

    def test_undefined_component_flagged(self):
        cfg = render_template()
        cfg["service"]["pipelines"]["traces"]["exporters"] = ["missing"]
        self.assertTrue(validate_template(cfg))

    def test_v1_leak_flagged(self):
        cfg = render_template()
        cfg["extensions"]["jaeger_query"]["base_path"] = "SPAN_STORAGE_TYPE"
        self.assertTrue(any("v1 env" in f for f in validate_template(cfg)))


if __name__ == "__main__":
    unittest.main()
