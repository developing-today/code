import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hidden_info_redaction_guard import check_projection

OWNERS = {"p1.hand": "p1", "p2.hand": "p2"}
SECRETS = {"p2.hand": "AS-KS"}


class RedactionTests(unittest.TestCase):
    def test_redacted_projection_ok(self):
        p = {"_viewer": "p1", "p1.hand": "QS-JS", "p2.hand": {"redacted": True}}
        self.assertEqual(check_projection("p1", p, OWNERS, SECRETS), [])

    def test_own_secret_visible_ok(self):
        p = {"_viewer": "p2", "p2.hand": "AS-KS"}
        self.assertEqual(check_projection("p2", p, OWNERS, {"p1.hand": "QS"}), [])

    def test_secret_field_leaked(self):
        p = {"_viewer": "p1", "p2.hand": "AS-KS"}
        self.assertIn(
            "secret-field-leaked:p2.hand", check_projection("p1", p, OWNERS, SECRETS)
        )

    def test_secret_value_nested_leaked(self):
        p = {"_viewer": "p1", "log": ["dealt", "AS-KS"]}
        self.assertIn(
            "secret-value-leaked:p2.hand", check_projection("p1", p, OWNERS, SECRETS)
        )

    def test_secret_value_in_text_leaked(self):
        p = {"_viewer": "p1", "note": "saw AS-KS earlier"}
        self.assertIn(
            "secret-value-leaked:p2.hand", check_projection("p1", p, OWNERS, SECRETS)
        )

    def test_placeholder_length_dict_leaks(self):
        p = {"_viewer": "p1", "p2.hand": {"redacted": True, "length": 5}}
        self.assertIn(
            "placeholder-leaks-length:p2.hand",
            check_projection("p1", p, OWNERS, SECRETS),
        )

    def test_placeholder_asterisks_leak_length(self):
        p = {"_viewer": "p1", "p2.hand": "*****"}
        self.assertIn(
            "placeholder-leaks-length:p2.hand",
            check_projection("p1", p, OWNERS, SECRETS),
        )

    def test_viewer_mismatch(self):
        p = {"_viewer": "p2", "p1.hand": "QS-JS"}
        self.assertIn(
            "viewer-mismatch:p2!=p1", check_projection("p1", p, OWNERS, SECRETS)
        )


if __name__ == "__main__":
    unittest.main()
