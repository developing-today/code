"""Regression cases for the optional HTML reader presentation."""

import importlib.util
from pathlib import Path
import unittest
from urllib.parse import urlencode


source = Path(__file__).resolve().parents[2] / "apps/atlas-notes/basic_html.py"
spec = importlib.util.spec_from_file_location("basic_html", source)
basic_html = importlib.util.module_from_spec(spec)
spec.loader.exec_module(basic_html)


class BasicHtmlTest(unittest.TestCase):
    def test_empty_and_unavailable_are_distinct_and_escape_provider_text(self):
        def results(status):
            return basic_html.ranked({"response": {"status": status, "hits": []}},
                                     "/atlas-notes/basic", "nonce", "session")

        self.assertIn("No matching notes", results({"kind": "ready"}))
        unavailable = results({"kind": "unavailable", "reason": "offline <b>now</b>"})
        self.assertIn("Search unavailable: offline &lt;b&gt;now&lt;/b&gt;", unavailable)
        self.assertNotIn("No matching notes", unavailable)

    def test_open_escapes_note_text_and_revision(self):
        class Notebook:
            @staticmethod
            def open(token, index, session):
                return {"source": {"source_id": "<note>", "revision_id": "r1"},
                        "provenance_id": "p&1", "text": "<p>text</p>"}

        fields = {"nonce": "nonce", "action": "open", "session": "reader", "index": "0", "token": "receipt"}
        code, body = basic_html.submit(urlencode(fields).encode(), "/atlas-notes/basic", "nonce", Notebook())
        self.assertEqual(code, 200)
        self.assertIn(b"&lt;note&gt;", body)
        self.assertIn(b"p&amp;1", body)
        self.assertIn(b"<pre>&lt;p&gt;text&lt;/p&gt;</pre>", body)

    def test_invalid_nonce_never_reaches_notebook(self):
        body = b"nonce=expired&action=session&account=reader-a"
        code, _ = basic_html.submit(body, "/atlas-notes/basic", "nonce", None)
        self.assertEqual(code, 403)
        with self.assertRaises(ValueError):
            basic_html.submit(body + b"&nonce=nonce", "/atlas-notes/basic", "nonce", None)


if __name__ == "__main__":
    unittest.main()
