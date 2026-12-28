import sys, unittest

sys.path.insert(0, "scripts")
from accept_encoding_negotiation_guard import (
    Negotiation,
    acceptable,
    parse_accept_encoding,
    validate,
)


def base(**kw):
    d = dict(handler="download")
    d.update(kw)
    return Negotiation(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_absent_field_any_coding(self):
        self.assertTrue(acceptable(None, "br"))
        self.assertEqual(validate([base(accept_encoding=None)]), [])

    def test_empty_field_identity_only(self):
        parsed = parse_accept_encoding("")
        self.assertTrue(acceptable(parsed, "identity"))
        self.assertFalse(acceptable(parsed, "gzip"))

    def test_identity_q0_refused(self):
        self.assertTrue(
            any(
                "refuses" in x
                for x in validate(
                    [
                        base(
                            accept_encoding="gzip, identity;q=0",
                            sent_coding="identity",
                            content_encoding=(),
                        )
                    ]
                )
            )
        )

    def test_star_q0_refuses_identity(self):
        self.assertFalse(acceptable(parse_accept_encoding("*;q=0"), "identity"))

    def test_406_with_acceptable_coding(self):
        self.assertTrue(any("406 although" in x for x in validate([base(status=406)])))

    def test_no_transform_proxy(self):
        self.assertTrue(
            any(
                "no-transform" in x
                for x in validate(
                    [base(proxy_transformed=True, cache_control="public, no-transform")]
                )
            )
        )

    def test_bad_qvalue_and_unknown_coding(self):
        findings = validate(
            [
                base(
                    accept_encoding="gzip;q=1.5, frobnicate",
                    sent_coding="identity",
                    content_encoding=(),
                )
            ]
        )
        self.assertTrue(any("outside 0..1" in x for x in findings))
        self.assertTrue(any("unknown content coding" in x for x in findings))


if __name__ == "__main__":
    unittest.main()
