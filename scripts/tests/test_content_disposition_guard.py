import sys, unittest

sys.path.insert(0, "scripts")
from content_disposition_guard import audit


def ep(**kw):
    d = {
        "name": "dl",
        "disposition": "attachment",
        "nosniff": True,
        "filename": "report.pdf",
        "filename_star": "utf-8''report.pdf",
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit([ep()]), [])

    def test_inline(self):
        self.assertTrue(
            any("attachment" in f for f in audit([ep(disposition="inline")]))
        )

    def test_nosniff(self):
        self.assertTrue(any("nosniff" in f for f in audit([ep(nosniff=False)])))

    def test_unsafe_filename(self):
        for fn in ['a"b.pdf', "a/b.pdf", "a\\b.pdf", "a\rb.pdf"]:
            self.assertTrue(audit([ep(filename=fn)]), fn)

    def test_non_ascii_filename(self):
        self.assertTrue(any("ASCII" in f for f in audit([ep(filename="résumé.pdf")])))

    def test_traversal(self):
        self.assertTrue(audit([ep(filename="..")]))

    def test_filename_star(self):
        self.assertTrue(any("filename*" in f for f in audit([ep(filename_star="")])))
        self.assertTrue(
            any("utf-8" in f for f in audit([ep(filename_star="iso-8859-1''x")]))
        )

    def test_user_inline_and_trailing(self):
        self.assertTrue(
            any(
                "inline" in f
                for f in audit([ep(disposition="inline", user_controlled=True)])
            )
        )
        self.assertTrue(audit([ep(filename="report.pdf ")]))


if __name__ == "__main__":
    unittest.main()
