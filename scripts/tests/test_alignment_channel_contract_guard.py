import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from alignment_channel_contract_guard import evaluate

GOOD = {
    "topology": "shared",
    "members": [{"name": "aster", "relied_on": True, "binding_verified": True}],
    "dispatches": [
        {
            "dispatch_id": "d1",
            "owner": "o",
            "scope": "s",
            "evidence": "e",
            "sender_verified": True,
            "states": ["ACK", "RESULT"],
            "result_in_thread": True,
            "claimed_complete": True,
        }
    ],
}


def variant(**kw):
    import copy

    r = copy.deepcopy(GOOD)
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(evaluate(GOOD), [])

    def test_no_topology(self):
        self.assertTrue(any("topology" in f for f in evaluate(variant(topology=None))))

    def test_pairwise_unjustified(self):
        self.assertTrue(
            any(
                "point-to-point" in f
                for f in evaluate(variant(topology="point_to_point"))
            )
        )

    def test_pairwise_justified(self):
        self.assertEqual(
            evaluate(
                variant(topology="point_to_point", pairwise_justification="private")
            ),
            [],
        )

    def test_unverified_member(self):
        self.assertTrue(
            any(
                "unverified" in f
                for f in evaluate(
                    variant(members=[{"name": "openclaw", "relied_on": True}])
                )
            )
        )

    def test_missing_field_and_dup(self):
        r = variant()
        r["dispatches"] = [
            dict(GOOD["dispatches"][0]),
            dict(GOOD["dispatches"][0], owner=None),
        ]
        fs = evaluate(r)
        self.assertTrue(any("duplicate" in f for f in fs))
        self.assertTrue(any("missing owner" in f for f in fs))

    def test_credentials_and_sender(self):
        r = variant()
        r["dispatches"][0].update(contains_credentials=True, sender_verified=False)
        fs = evaluate(r)
        self.assertTrue(any("credentials" in f for f in fs))
        self.assertTrue(any("unverified sender" in f for f in fs))

    def test_result_thread_and_complete(self):
        r = variant()
        r["dispatches"][0].update(result_in_thread=False)
        self.assertTrue(any("thread" in f for f in evaluate(r)))
        r2 = variant()
        r2["dispatches"][0].update(states=["ACK"])
        self.assertTrue(any("without RESULT" in f for f in evaluate(r2)))


if __name__ == "__main__":
    unittest.main()
