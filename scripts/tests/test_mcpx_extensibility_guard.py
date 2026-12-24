import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mcpx_extensibility_guard import audit_extension, audit_hook, indistinguishable

OK = {
    "kind": "plugin",
    "manifest": True,
    "servers_entry": True,
    "calls": ["tools/list"],
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(audit_extension(OK, {"tools/list"}), [])

    def test_plugin_open(self):
        self.assertTrue(
            audit_extension({**OK, "uses_plugin_open": True}, {"tools/list"})
        )

    def test_in_process(self):
        self.assertTrue(
            audit_extension({**OK, "loads_in_process": True}, {"tools/list"})
        )

    def test_undeclared_op(self):
        self.assertTrue(
            any(
                "backlog" in f
                for f in audit_extension({**OK, "calls": ["secret/op"]}, {"tools/list"})
            )
        )

    def test_private_surface(self):
        self.assertTrue(
            audit_extension({**OK, "private_surface": True}, {"tools/list"})
        )

    def test_no_manifest(self):
        self.assertTrue(audit_extension({**OK, "manifest": False}, {"tools/list"}))

    def test_hook(self):
        self.assertEqual(audit_hook({"event": "e", "config_entry": True}, {"e"}), [])
        self.assertTrue(audit_hook({"event": "x", "config_entry": True}, {"e"}))

    def test_indistinguishable(self):
        self.assertEqual(
            indistinguishable(
                [{"name": "a", "surface": ["t"]}, {"name": "b", "surface": ["t"]}]
            ),
            [],
        )
        self.assertTrue(
            indistinguishable(
                [{"name": "a", "surface": ["t"]}, {"name": "b", "surface": []}]
            )
        )


if __name__ == "__main__":
    unittest.main()
