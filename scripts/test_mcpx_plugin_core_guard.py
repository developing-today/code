import unittest
from mcpx_plugin_core_guard import evaluate

OK = {
    "core_imports": ["net"],
    "adapters": [{"harness": "opencode", "imports_core": True, "lines": 10}],
    "required_harnesses": ["opencode"],
    "discovery_rungs": ["info-file", "spawn-binary"],
    "socket_transport": "unix-socket",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_core_import(self):
        self.assertIn(
            "core-imports-harness:opencode/plugin",
            evaluate({**OK, "core_imports": ["opencode/plugin"]}),
        )

    def test_missing(self):
        self.assertIn(
            "missing-adapter:codex",
            evaluate({**OK, "required_harnesses": ["opencode", "codex"]}),
        )

    def test_dup_logic(self):
        self.assertIn(
            "adapter-duplicates-core:opencode",
            evaluate(
                {
                    **OK,
                    "adapters": [
                        {
                            "harness": "opencode",
                            "imports_core": True,
                            "duplicates_core_logic": True,
                        }
                    ],
                }
            ),
        )

    def test_not_core(self):
        self.assertIn(
            "adapter-not-using-core:pi",
            evaluate({**OK, "adapters": [{"harness": "pi"}]}),
        )

    def test_spawn_rung(self):
        self.assertIn(
            "binary-spawn-not-last-rung",
            evaluate({**OK, "discovery_rungs": ["spawn-binary", "socket"]}),
        )

    def test_bun(self):
        self.assertIn(
            "nonportable-socket-transport",
            evaluate({**OK, "socket_transport": "bun-fetch"}),
        )

    def test_thin(self):
        self.assertIn(
            "adapter-not-thin:opencode",
            evaluate(
                {
                    **OK,
                    "adapters": [
                        {"harness": "opencode", "imports_core": True, "lines": 9999}
                    ],
                }
            ),
        )


if __name__ == "__main__":
    unittest.main()
