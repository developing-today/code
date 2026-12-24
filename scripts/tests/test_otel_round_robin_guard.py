import sys, unittest

sys.path.insert(0, "scripts")
from otel_round_robin_guard import check_pipeline, check_config


class T(unittest.TestCase):
    def test_plain_pipeline_clean(self):
        self.assertEqual(check_pipeline(["otlp"], ["batch"], ["otlp"]), [])

    def test_deprecated_name_flagged(self):
        self.assertTrue(
            any("deprecated" in m for _, m in check_pipeline(["roundrobin"], ["batch"]))
        )
        self.assertTrue(
            any(
                "deprecated" in m
                for _, m in check_pipeline(["otlp"], ["batch"], ["roundrobin/2"])
            )
        )

    def test_stateful_downstream_of_round_robin(self):
        for proc in ("tail_sampling", "groupbytrace", "groupbyattrs"):
            self.assertTrue(
                any(
                    "partial traces" in m
                    for _, m in check_pipeline(["round_robin"], [proc])
                )
            )

    def test_loadbalancing_affinity_ok(self):
        self.assertEqual(
            check_pipeline(["loadbalancing"], ["tail_sampling", "batch"]), []
        )

    def test_stateless_downstream_ok(self):
        self.assertEqual(
            check_pipeline(["round_robin"], ["batch", "memory_limiter"]), []
        )

    def test_single_exporter_warns(self):
        self.assertTrue(
            any(
                "single" in m
                for _, m in check_pipeline(["otlp"], ["batch"], ["round_robin"])
            )
        )

    def test_config_yaml_pipeline(self):
        cfg = (
            "service:\n  pipelines:\n    traces:\n"
            "      receivers: [round_robin]\n"
            "      processors: [tail_sampling, batch]\n"
            "      exporters: [otlp]\n"
        )
        self.assertTrue(any("partial traces" in m for _, m in check_config(cfg)))

    def test_config_deprecated_and_routing_key(self):
        self.assertTrue(
            any(
                "deprecated" in m
                for _, m in check_config("connectors:\n  roundrobin:\n")
            )
        )
        cfg = "routing_key: service\nprocessors:\n  tail_sampling:\n"
        self.assertTrue(any("traceID" in m for _, m in check_config(cfg)))


if __name__ == "__main__":
    unittest.main()
