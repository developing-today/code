"""Administration-by-intent router tests (#1931)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "mcpx_intent_router.py"
spec = importlib.util.spec_from_file_location("mcpx_intent_router", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

OPS = [
    mod.Operation(
        "server.restart",
        ("restart", "server"),
        {"name": "str", "delay": "int"},
        ("name",),
        "write",
    ),
    mod.Operation(
        "server.kill",
        ("kill", "server", "session"),
        {"name": "str"},
        ("name",),
        "destructive",
    ),
    mod.Operation("config.get", ("get", "config"), {}, (), "read"),
    mod.Operation(
        "config.set",
        ("set", "config"),
        {"key": "str", "value": "str"},
        ("key", "value"),
        "write",
    ),
]


class IntentRouterTest(unittest.TestCase):
    def test_routes_declared_operation_with_typed_args(self):
        got = mod.route("restart server name=alpha delay=5", OPS)
        self.assertIsInstance(got, mod.Route)
        self.assertEqual(got.args, {"name": "alpha", "delay": 5})

    def test_unknown_sentence_refused_not_invented(self):
        got = mod.route("frobnicate the widget", OPS)
        self.assertIsInstance(got, mod.Refusal)
        self.assertEqual(got.reason, "unknown")

    def test_ambiguous_tie_refused_with_candidates(self):
        got = mod.route("config", OPS)
        self.assertIsInstance(got, mod.Refusal)
        self.assertEqual(got.reason, "ambiguous")
        self.assertEqual(got.candidates, ("config.get", "config.set"))

    def test_destructive_needs_confirmation(self):
        got = mod.route("kill server session name=alpha", OPS)
        self.assertEqual(got.reason, "needs_confirmation")
        ok = mod.route("kill server session name=alpha", OPS, confirmed=True)
        self.assertIsInstance(ok, mod.Route)

    def test_missing_required_arg_refused(self):
        got = mod.route("restart server", OPS)
        self.assertEqual(got.reason, "bad_args")

    def test_undeclared_arg_refused(self):
        got = mod.route("restart server name=a shell=rm", OPS)
        self.assertEqual(got.reason, "bad_args")

    def test_mistyped_arg_refused(self):
        got = mod.route("restart server name=a delay=soon", OPS)
        self.assertEqual(got.reason, "bad_args")


if __name__ == "__main__":
    unittest.main()
