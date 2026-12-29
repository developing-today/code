import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from capability_gateway_policy import Request, audit_link, authorize


def req(**kw):
    base = dict(
        route="/v1/graph/query", proof="dpop", session_budget=10, audit_prev_hash="abc"
    )
    base.update(kw)
    return Request(**base)


class T(unittest.TestCase):
    def test_sound_request(self):
        self.assertTrue(authorize(req())[0])
        self.assertTrue(authorize(req(proof="rfc9421", route="/v1/graph/records"))[0])

    def test_unknown_route_refused(self):
        self.assertFalse(authorize(req(route="/v1/graph/admin"))[0])

    def test_fragment_must_upgrade(self):
        ok, reason = authorize(req(proof="bearer-fragment"))
        self.assertFalse(ok)
        self.assertIn("DPoP", reason)
        self.assertFalse(authorize(req(proof="none"))[0])

    def test_depth_one_only(self):
        self.assertFalse(authorize(req(binding_depth=2))[0])
        self.assertFalse(authorize(req(binding_depth=0))[0])

    def test_activitypub_read_only(self):
        self.assertTrue(authorize(req(via_activitypub=True))[0])
        self.assertFalse(
            authorize(req(via_activitypub=True, route="/v1/graph/records"))[0]
        )

    def test_budget_enforced(self):
        self.assertFalse(authorize(req(session_spent=9, cost=2))[0])
        self.assertTrue(authorize(req(session_spent=9, cost=1))[0])
        self.assertFalse(authorize(req(session_budget=0))[0])
        self.assertFalse(authorize(req(cost=-1))[0])

    def test_audit_prev_hash_required(self):
        self.assertFalse(authorize(req(audit_prev_hash=" "))[0])

    def test_audit_chain(self):
        self.assertTrue(audit_link("a", "b")[0])
        self.assertFalse(audit_link("a", "a")[0])
        self.assertFalse(audit_link("", "b")[0])
        self.assertFalse(audit_link("a", "")[0])


if __name__ == "__main__":
    unittest.main()
