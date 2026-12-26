import sys, unittest

sys.path.insert(0, "scripts")
from vary_trailer_cache_key_guard import StoredResponse, validate


def base(**kw):
    d = dict(
        cache="edge", trailer_declared=("x-checksum",), trailer_sent=("x-checksum",)
    )
    d.update(kw)
    return StoredResponse(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_vary_star_reuse(self):
        self.assertTrue(
            any(
                "without revalidation" in x
                for x in validate([base(vary=("*",), reused_without_revalidation=True)])
            )
        )

    def test_vary_star_combined(self):
        self.assertTrue(
            any(
                "combined" in x for x in validate([base(vary=("*", "accept-encoding"))])
            )
        )

    def test_key_omits_vary(self):
        self.assertTrue(
            any("omits Vary" in x for x in validate([base(key_includes_vary=False)]))
        )

    def test_cardinality_bounds(self):
        findings = validate(
            [base(vary=tuple(f"x-h{i}" for i in range(8)), variant_count=500)]
        )
        self.assertTrue(any("cardinality bound" in x for x in findings))
        self.assertTrue(any("stored variants" in x for x in findings))

    def test_forbidden_trailer_field(self):
        self.assertTrue(
            any(
                "forbidden trailer" in x
                for x in validate(
                    [
                        base(
                            trailer_declared=("content-length",),
                            trailer_sent=("content-length",),
                        )
                    ]
                )
            )
        )

    def test_undeclared_trailer_field(self):
        self.assertTrue(
            any("not declared" in x for x in validate([base(trailer_declared=())]))
        )

    def test_trailers_without_te(self):
        self.assertTrue(
            any("TE: trailers" in x for x in validate([base(te_trailers=False)]))
        )


if __name__ == "__main__":
    unittest.main()
