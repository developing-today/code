"""MIME encoded-word guardrail tests (#27414)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "mime_encoded_word.py"
spec = importlib.util.spec_from_file_location("mime_encoded_word", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class MimeEncodedWordTest(unittest.TestCase):
    def test_plain_ascii_unchanged(self):
        self.assertEqual(mod.encode_header_text("Weekly report"), "Weekly report")

    def test_long_text_chunks_within_75_chars(self):
        text = "Réunion — ordre du jour très détaillé pour demain matin, merci"
        encoded = mod.encode_header_text(text)
        words = mod.find_encoded_words(encoded)
        self.assertGreater(len(words), 1)
        self.assertTrue(all(len(w) <= 75 for w in words))
        self.assertEqual(mod.decode_encoded_words(encoded), text)

    def test_chunking_never_splits_code_point(self):
        # Four-byte emoji straddling every possible chunk boundary.
        text = "🎉" * 40
        encoded = mod.encode_header_text(text)
        self.assertTrue(all(len(w) <= 75 for w in mod.find_encoded_words(encoded)))
        self.assertEqual(mod.decode_encoded_words(encoded), text)

    def test_q_encoding_round_trip(self):
        text = "Café fermé le dimanche — à bientôt"
        encoded = mod.encode_header_text(text, encoding="Q")
        self.assertTrue(all(len(w) <= 75 for w in mod.find_encoded_words(encoded)))
        self.assertEqual(mod.decode_encoded_words(encoded), text)

    def test_double_encoding_refused(self):
        with self.assertRaises(ValueError):
            mod.encode_header_text("=?utf-8?B?Q2Fmw6k=?=")

    def test_overlong_word_flagged(self):
        word = "=?utf-8?B?" + "QQ==" * 30 + "?="
        self.assertTrue(any("75" in f for f in mod.validate_encoded_word(word)))

    def test_bad_base64_and_bad_q_escape_flagged(self):
        self.assertTrue(mod.validate_encoded_word("=?utf-8?B?!!!?="))
        self.assertTrue(mod.validate_encoded_word("=?utf-8?Q?caf=ZZ?="))
        self.assertEqual(mod.validate_encoded_word("=?utf-8?Q?caf=C3=A9?="), [])

    def test_forbidden_contexts_rejected(self):
        word = "=?utf-8?B?Q2Fmw6k=?="
        for context in ("addr-spec", "quoted-string", "content-disposition-param"):
            findings = mod.check_context(context, f"x {word} y")
            self.assertTrue(any("RFC 2231" in f for f in findings), context)
        self.assertEqual(mod.check_context("phrase", word), [])
        self.assertEqual(mod.check_context("addr-spec", "user@example.com"), [])


if __name__ == "__main__":
    unittest.main()
