import sys, unittest

sys.path.insert(0, "scripts")
from cargo_resolver3_guard import audit


def ws(**kw):
    d = {
        "path": "pkgs/id",
        "virtual": True,
        "resolver": "3",
        "rust_version": "1.85",
        "ci_modes": ["declared-msrv", "allow-incompatible"],
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit([ws()]), [])

    def test_non_virtual_skipped(self):
        self.assertEqual(audit([{"path": "x", "virtual": False}]), [])

    def test_resolver2(self):
        self.assertTrue(any("resolver" in f for f in audit([ws(resolver="2")])))

    def test_missing_resolver(self):
        self.assertTrue(audit([ws(resolver=None)]))

    def test_exception_complete(self):
        self.assertEqual(
            audit(
                [
                    ws(
                        resolver="2",
                        exception={
                            "reason": "r",
                            "owner": "o",
                            "expires": "2027-01-01",
                        },
                    )
                ]
            ),
            [],
        )

    def test_exception_incomplete(self):
        f = audit([ws(resolver="2", exception={"reason": "r"})])
        self.assertEqual(len([x for x in f if "exception missing" in x]), 2)

    def test_msrv_and_ci(self):
        f = audit([ws(rust_version=None, ci_modes=[])])
        self.assertEqual(len(f), 3)

    def test_stale_exception(self):
        self.assertTrue(
            any(
                "stale" in f
                for f in audit(
                    [ws(exception={"reason": "r", "owner": "o", "expires": "2027"})]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
