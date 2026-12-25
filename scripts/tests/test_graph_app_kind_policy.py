import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from graph_app_kind_policy import AppDecl, may_act, validate_decl


class T(unittest.TestCase):
    def test_dashboard_read_only(self):
        d = AppDecl("live_dashboard", "ns")
        self.assertTrue(may_act(d, "subscribe", target_namespace="ns")[0])
        self.assertFalse(may_act(d, "delete", target_namespace="ns")[0])

    def test_unknown_kind(self):
        self.assertTrue(validate_decl(AppDecl("nope", "ns")))
        self.assertFalse(
            may_act(AppDecl("nope", "ns"), "read", target_namespace="ns")[0]
        )

    def test_namespace_required(self):
        self.assertTrue(
            any("namespace" in f for f in validate_decl(AppDecl("live_dashboard", " ")))
        )

    def test_external_needs_endpoint(self):
        self.assertTrue(validate_decl(AppDecl("external_bridge", "ns")))
        self.assertEqual(
            validate_decl(
                AppDecl("external_bridge", "ns", external_endpoint="https://x")
            ),
            [],
        )

    def test_internal_endpoint_refused(self):
        self.assertTrue(
            validate_decl(
                AppDecl("namespace_curator", "ns", external_endpoint="https://x")
            )
        )

    def test_curator_writes_own_namespace(self):
        c = AppDecl("namespace_curator", "ns")
        self.assertTrue(may_act(c, "apply", target_namespace="ns")[0])
        self.assertFalse(may_act(c, "apply", target_namespace="other")[0])

    def test_creator_write_needs_grant(self):
        c = AppDecl("external_creator", "ns", external_endpoint="https://x")
        self.assertFalse(may_act(c, "apply", target_namespace="ns")[0])
        g = AppDecl(
            "external_creator", "ns", write_grant="g", external_endpoint="https://x"
        )
        self.assertTrue(may_act(g, "apply", target_namespace="ns")[0])

    def test_gatherer_never_mutates(self):
        t = AppDecl("tournament_gatherer", "ns")
        self.assertTrue(may_act(t, "gather", target_namespace="ns")[0])
        self.assertFalse(may_act(t, "mutate", target_namespace="ns")[0])
        self.assertTrue(
            validate_decl(AppDecl("tournament_gatherer", "ns", write_grant="g"))
        )


if __name__ == "__main__":
    unittest.main()
