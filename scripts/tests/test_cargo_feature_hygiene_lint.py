import sys, unittest

sys.path.insert(0, "scripts")
from cargo_feature_hygiene_lint import lint_manifest, lint_source


class T(unittest.TestCase):
    def test_bare_optional_dep_flagged(self):
        m = {
            "dependencies": {"serde": {"optional": True}},
            "features": {"json": ["serde"]},
        }
        self.assertTrue(any("dep:serde" in x for _, x in lint_manifest(m)))

    def test_dep_syntax_clean(self):
        m = {
            "dependencies": {"serde": {"optional": True}},
            "features": {"json": ["dep:serde"]},
        }
        self.assertEqual(lint_manifest(m), [])

    def test_dep_undeclared(self):
        m = {"features": {"json": ["dep:serde"]}}
        self.assertTrue(any("not a declared" in x for _, x in lint_manifest(m)))

    def test_dep_non_optional(self):
        m = {"dependencies": {"serde": "1"}, "features": {"json": ["dep:serde"]}}
        self.assertTrue(any("not optional" in x for _, x in lint_manifest(m)))

    def test_dep_feature_forward_undeclared(self):
        m = {"features": {"json": ["serde/std"]}}
        self.assertTrue(any("not a declared" in x for _, x in lint_manifest(m)))

    def test_plain_feature_ref_clean(self):
        m = {"features": {"default": ["json"], "json": []}}
        self.assertEqual(lint_manifest(m), [])

    def test_extensible_enum_needs_non_exhaustive(self):
        src = "pub enum Kind { A }\n#[non_exhaustive]\npub enum Mode { B }"
        f = lint_source(src, extensible=("Kind", "Mode"))
        self.assertEqual(len(f), 1)
        self.assertIn("Kind", f[0][1])

    def test_sealed_trait_bound(self):
        bad = lint_source("pub trait Internal { fn f(&self); }", sealed=("Internal",))
        good = lint_source(
            "pub trait Internal: private::Sealed { fn f(&self); }", sealed=("Internal",)
        )
        self.assertEqual(len(bad), 1)
        self.assertEqual(good, [])


if __name__ == "__main__":
    unittest.main()
