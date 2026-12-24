"""RFC 5322 message tests (#27330). Oracle: RFC 5322 sections 2.1.1,
2.2.3, 2.3 and 3.6.2."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc5322_message.py"
spec = importlib.util.spec_from_file_location("rfc5322_message", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def msg(*header_lines, body=b"hello"):
    return b"\r\n".join(header_lines) + b"\r\n\r\n" + body


class Rfc5322Test(unittest.TestCase):
    def test_valid_single_author(self):
        parsed = mod.validate_message(
            msg(b"From: a@example.com", b"Subject: hi")
        )
        self.assertEqual(parsed["body"], b"hello")
        self.assertEqual(parsed["warnings"], [])

    def test_bare_cr_and_lf_rejected(self):
        for bad in (
            b"From: a@example.com\nSubject: hi\r\n\r\nx",
            b"From: a@example.com\rSubject: hi\r\n\r\nx",
            b"From: a@example.com\r\n\r\nbody\nline",
            b"From: a@example.com\r\n\r\nbody\rline",
        ):
            with self.assertRaises(mod.MessageError, msg=repr(bad)):
                mod.validate_message(bad)

    def test_998_ceiling_and_78_warning(self):
        ok = msg(b"From: a@example.com", b"X-Long: " + b"x" * 990)
        self.assertEqual(len(ok.split(b"\r\n")[1]), 998)
        parsed = mod.validate_message(ok)
        self.assertTrue(parsed["warnings"])  # over 78, under 998
        too_long = msg(b"From: a@example.com", b"X-Long: " + b"x" * 991)
        with self.assertRaises(mod.MessageError):
            mod.validate_message(too_long)

    def test_unfolding_removes_crlf_keeps_wsp(self):
        parsed = mod.validate_message(
            msg(b"From: a@example.com", b"Subject: one", b"\ttwo  three")
        )
        subject = dict(parsed["headers"])["Subject"]
        self.assertEqual(subject, " one\ttwo  three")

    def test_from_sender_cardinality(self):
        # Two authors without Sender: refused.
        with self.assertRaises(mod.MessageError):
            mod.validate_message(msg(b"From: a@example.com, b@example.com"))
        # Two authors with one Sender mailbox: accepted.
        mod.validate_message(
            msg(
                b"From: a@example.com, b@example.com",
                b"Sender: s@example.com",
            )
        )
        # Sender with two mailboxes: refused.
        with self.assertRaises(mod.MessageError):
            mod.validate_message(
                msg(
                    b"From: a@example.com",
                    b"Sender: s@example.com, t@example.com",
                )
            )
        # Missing From, duplicated From, duplicated Sender: refused.
        for bad in (
            msg(b"Subject: hi"),
            msg(b"From: a@example.com", b"From: b@example.com"),
            msg(
                b"From: a@example.com",
                b"Sender: s@example.com",
                b"Sender: t@example.com",
            ),
        ):
            with self.assertRaises(mod.MessageError):
                mod.validate_message(bad)

    def test_mailbox_counting_ignores_quoted_commas(self):
        self.assertEqual(
            mod.count_mailboxes('"Last, First" <a@example.com>'), 1
        )
        self.assertEqual(
            mod.count_mailboxes("a@example.com (comment, here), b@example.com"),
            2,
        )
        with self.assertRaises(mod.MessageError):
            mod.count_mailboxes("a@example.com,, b@example.com")

    def test_emit_folds_and_round_trips(self):
        headers = [
            ("From", "a@example.com"),
            ("Subject", "word " * 30),
        ]
        wire = mod.emit_message(headers, b"body")
        for line in wire.split(b"\r\n"):
            self.assertLessEqual(len(line), 78)
        parsed = mod.validate_message(wire)
        self.assertEqual(parsed["body"], b"body")
        subject = dict(parsed["headers"])["Subject"]
        self.assertEqual(subject.split(), ["word"] * 30)

    def test_emit_rejects_bare_crlf_and_unfoldable(self):
        with self.assertRaises(mod.MessageError):
            mod.emit_message([("From", "a@example.com\nBcc: x@example.com")])
        with self.assertRaises(mod.MessageError):
            mod.emit_message(
                [("From", "a@example.com"), ("X-Long", "x" * 2000)]
            )


if __name__ == "__main__":
    unittest.main()
