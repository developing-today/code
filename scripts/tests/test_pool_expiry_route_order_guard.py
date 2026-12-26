import sys, unittest

sys.path.insert(0, "scripts")
from pool_expiry_route_order_guard import RouteChain, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate(
                [
                    RouteChain(
                        "scout", ("deepseek", "beam", "sol"), (4, 8, 2), "sol", True
                    )
                ]
            ),
            [],
        )

    def test_misordered(self):
        self.assertTrue(
            any(
                "expires before" in x
                for x in validate([RouteChain("scout", ("beam", "deepseek"), (8, 4))])
            )
        )

    def test_reserve_unnamed(self):
        self.assertTrue(
            any(
                "policy note" in x
                for x in validate(
                    [RouteChain("summit", ("opus", "sol"), (8, 2), "sol", False)]
                )
            )
        )

    def test_reserve_not_finding(self):
        self.assertEqual(
            validate([RouteChain("summit", ("opus", "sol"), (8, 2), "sol", True)]), []
        )

    def test_unknown_expiry(self):
        self.assertTrue(
            any(
                "unknown" in x for x in validate([RouteChain("x", ("a", "b"), (-1, 4))])
            )
        )

    def test_duplicate_plan(self):
        self.assertTrue(
            any(
                "duplicate" in x
                for x in validate([RouteChain("x", ("a", "a"), (4, 8))])
            )
        )

    def test_length_mismatch(self):
        self.assertTrue(
            any("mismatch" in x for x in validate([RouteChain("x", ("a",), (4, 8))]))
        )

    def test_fallback_pass_checked(self):
        self.assertTrue(
            any(
                "expires before" in x
                for x in validate(
                    [RouteChain("specialist-fallback", ("argon", "spark"), (120, 8))]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
