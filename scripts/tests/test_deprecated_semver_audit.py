import sys, unittest

sys.path.insert(0, "scripts")
from deprecated_semver_audit import audit, find_deprecated, parse_version


class T(unittest.TestCase):
    def test_parse_version(self):
        self.assertEqual(parse_version("1.2.3"), (1, 2, 3))
        self.assertIsNone(parse_version("1.2"))
        self.assertIsNone(parse_version("soon"))

    def test_good_attribute(self):
        src = '#[deprecated(since = "1.2.0", note = "use new_fn")]\npub fn old() {}'
        self.assertEqual(audit(src, "1.3.0"), [])

    def test_bare_deprecated(self):
        f = audit("#[deprecated]\npub fn a() {}", "1.0.0")
        self.assertTrue(any("without since" in m for _, m in f))

    def test_invalid_semver_since(self):
        f = audit('#[deprecated(since = "next", note = "x")]\npub fn a() {}')
        self.assertTrue(any("not valid SemVer" in m for _, m in f))

    def test_future_since(self):
        f = audit('#[deprecated(since = "2.0.0", note = "x")]\npub fn a() {}', "1.0.0")
        self.assertTrue(any("future" in m for _, m in f))

    def test_missing_note_warning(self):
        f = audit('#[deprecated(since = "1.0.0")]\npub fn a() {}', "1.1.0")
        self.assertEqual(f[0][0], "warning")

    def test_find_reports_line(self):
        src = 'fn a() {}\n\n#[deprecated(since = "0.1.0", note = "n")]\nfn b() {}'
        self.assertEqual(find_deprecated(src)[0]["line"], 3)

    def test_bad_crate_version_raises(self):
        with self.assertRaises(ValueError):
            audit("", "not-a-version")


if __name__ == "__main__":
    unittest.main()
