import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from nfc_preview_intake import *


def uri_message(uri):
    payload = b"\x00" + uri.encode()
    return bytes([0xD1, 0x01, len(payload)]) + b"U" + payload


class T(unittest.TestCase):
    def test_well_formed_uri_record(self):
        parsed = parse_ndef(uri_message("id://notes/abc-123"))
        self.assertEqual(parsed["result"], "parsed")
        cand = decode_uri_candidate(parsed["records"])
        self.assertEqual(cand["uri"], "id://notes/abc-123")

    def test_malformed_oversized_and_trailing_refused(self):
        self.assertEqual(parse_ndef(b"\xd1\x01")["result"], "refused")
        self.assertEqual(
            parse_ndef(b"\x00" * (MAX_NDEF_BYTES + 1))["result"], "refused"
        )
        self.assertEqual(
            parse_ndef(uri_message("id://a/b") + b"\x00")["result"], "refused"
        )
        truncated = bytes([0xD1, 0x01, 50]) + b"U" + b"\x00id://a/b"
        self.assertEqual(parse_ndef(truncated)["result"], "refused")

    def test_non_uri_and_multi_record_ambiguous(self):
        text_payload = b"\x02enhello"
        text_msg = bytes([0xD1, 0x01, len(text_payload)]) + b"T" + text_payload
        parsed = parse_ndef(text_msg)
        self.assertEqual(decode_uri_candidate(parsed["records"])["result"], "refused")
        # Two URI records: first without ME, second with ME.
        p1 = b"\x00id://a/1"
        p2 = b"\x00id://a/2"
        multi = (
            bytes([0x91, 0x01, len(p1)])
            + b"U"
            + p1
            + bytes([0x51, 0x01, len(p2)])
            + b"U"
            + p2
        )
        parsed = parse_ndef(multi)
        self.assertEqual(parsed["result"], "parsed")
        self.assertIn("ambiguous", decode_uri_candidate(parsed["records"])["reason"])

    def test_normalize_rejects_external_and_userinfo(self):
        self.assertEqual(normalize_id_uri("https://example.com/x")["result"], "refused")
        self.assertEqual(normalize_id_uri("id://user@notes/abc")["result"], "refused")
        self.assertEqual(normalize_id_uri("id://notes/abc")["result"], "ok")
        self.assertEqual(
            normalize_id_uri("id://notes/" + "a" * 600)["result"], "refused"
        )

    def test_duplicate_reads_one_preview(self):
        s = ScanSession()
        self.assertEqual(s.present("id://notes/abc"), "preview")
        self.assertEqual(s.present("id://notes/abc"), "duplicate-suppressed")
        s.interrupt()
        self.assertEqual(s.present("id://notes/abc"), "session-interrupted")

    def test_reader_outcomes_distinct_and_offline_cache(self):
        for reader in ("permission-denied", "canceled", "unsupported"):
            d = preview_decision("id://notes/abc", reader, "permitted", cached=True)
            self.assertEqual(d["result"], reader)
            self.assertEqual(d["actions"], [])
        self.assertEqual(
            preview_decision("id://notes/abc", "offline", "permitted", cached=False)[
                "result"
            ],
            "offline",
        )
        self.assertEqual(
            preview_decision("id://notes/abc", "offline", "permitted", cached=True)[
                "result"
            ],
            "preview",
        )

    def test_unknown_revoked_indistinguishable_uid_not_credential(self):
        unknown = preview_decision("id://notes/abc", "ready", "unknown", False)
        revoked = preview_decision(
            "id://notes/abc", "ready", "revoked", False, tag_uid="04:DE:AD:BE:EF"
        )
        self.assertEqual(unknown, revoked)
        self.assertEqual(unknown["result"], "not-available")
        ok = preview_decision(
            "id://notes/abc", "ready", "permitted", False, tag_uid="04:DE:AD:BE:EF"
        )
        self.assertEqual(ok["actions"], ["show-preview"])
        self.assertTrue(ok["read_only"])


if __name__ == "__main__":
    unittest.main()
