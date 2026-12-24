import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from smtp_8bitmime import (content_is_8bit, decide_relay,
                           downgrade_quoted_printable,
                           parse_body_param, parse_ehlo_extensions,
                           validate_message)


class Smtp8bitmimeTests(unittest.TestCase):
    def test_parse_ehlo(self):
        exts = parse_ehlo_extensions(
            ["250-mail.example", "250-8BITMIME", "250 SIZE 1000"])
        self.assertIn("8BITMIME", exts)
        self.assertIn("SIZE", exts)

    def test_parse_body_param(self):
        self.assertEqual(
            parse_body_param("MAIL FROM:<a@b> BODY=8BITMIME SIZE=10"),
            "8BITMIME")
        self.assertIsNone(parse_body_param("MAIL FROM:<a@b>"))
        with self.assertRaises(ValueError):
            parse_body_param("MAIL FROM:<a@b> BODY=BINARYMIME")

    def test_content_is_8bit(self):
        self.assertFalse(content_is_8bit(b"plain ascii"))
        self.assertTrue(content_is_8bit("héllo".encode()))

    def test_send_8bit_to_capable_peer(self):
        self.assertEqual(decide_relay("héllo".encode(), "8BITMIME",
                                      {"8BITMIME"}), "send-8bit")

    def test_downgrade_text_to_7bit_peer(self):
        self.assertEqual(decide_relay("héllo".encode(), "8BITMIME", set()),
                         "downgrade")

    def test_bounce_non_downgradable(self):
        self.assertEqual(decide_relay(b"\xff", "8BITMIME", set(),
                                      "application/octet-stream"), "bounce")

    def test_bounce_broken_7bit_promise(self):
        self.assertEqual(decide_relay("héllo".encode(), "7BIT",
                                      {"8BITMIME"}), "bounce")

    def test_validate_message(self):
        self.assertEqual(validate_message(b"Subject: x\r\n\r\nbody"), [])
        self.assertTrue(validate_message(b"bad\x00nul"))
        self.assertTrue(validate_message(b"bare\nlf"))
        self.assertTrue(validate_message(b"x" * 999))

    def test_downgrade_qp_lossless_shape(self):
        out = downgrade_quoted_printable("héllo = ok\r\nnext ".encode())
        self.assertEqual(out, b"h=C3=A9llo =3D ok\r\nnext=20")
        long_out = downgrade_quoted_printable(("é" * 40).encode())
        self.assertTrue(all(len(l) <= 76 for l in long_out.split(b"\r\n")))


if __name__ == "__main__":
    unittest.main()
