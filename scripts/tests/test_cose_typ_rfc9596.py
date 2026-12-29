import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from cose_typ_rfc9596 import validate_typ, normalize_media_type, self_check


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_ok_media(self):
        self.assertEqual(
            validate_typ({16: "application/cwt"}, {}, ["application/cwt"]), []
        )

    def test_case_insensitive(self):
        self.assertEqual(
            validate_typ({16: "Application/CWT"}, {}, ["application/cwt"]), []
        )

    def test_missing_protected(self):
        self.assertTrue(
            any("missing" in f for f in validate_typ({}, {}, ["application/cwt"]))
        )

    def test_unprotected_not_trusted(self):
        f = validate_typ({}, {16: "application/cwt"}, ["application/cwt"])
        self.assertTrue(any("unprotected" in x for x in f))

    def test_wrong_media_replay(self):
        self.assertTrue(
            validate_typ({16: "application/eat+cwt"}, {}, ["application/cwt"])
        )

    def test_content_format(self):
        self.assertEqual(validate_typ({16: 60}, {}, [], [60]), [])
        self.assertTrue(validate_typ({16: 61}, {}, [], [60]))
        self.assertTrue(validate_typ({16: -1}, {}, [], [60]))

    def test_malformed_and_no_allowlist(self):
        self.assertTrue(validate_typ({16: "not a media type"}, {}, ["application/cwt"]))
        self.assertTrue(validate_typ({16: "application/cwt"}, {}))
        self.assertEqual(
            normalize_media_type("Text/Plain; Charset=UTF-8"),
            "text/plain;charset=UTF-8",
        )


if __name__ == "__main__":
    unittest.main()
