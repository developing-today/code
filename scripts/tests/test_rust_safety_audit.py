"""Rust safety audit tests (#26482 #26478 #25959 #25883)."""

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_safety_audit.py"
spec = importlib.util.spec_from_file_location("rust_safety_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

P = Path("pkgs/x/src/lib.rs")


class PinProjectionTest(unittest.TestCase):
    def test_unjustified_pin_projection_flagged(self):
        bad = mod.audit_rust_source(P, "let p = unsafe { Pin::new_unchecked(&mut x) };")
        self.assertEqual(len(bad), 1)
        self.assertIn("#26482", bad[0])

    def test_map_unchecked_mut_flagged(self):
        bad = mod.audit_rust_source(P, "self.as_mut().map_unchecked_mut(|s| &mut s.f)")
        self.assertEqual(len(bad), 1)

    def test_safety_comment_with_invariants_passes(self):
        src = (
            "// SAFETY: field is structurally pinned; type is not "
            "Unpin, Drop does not move it, not repr(packed).\n"
            "let p = unsafe { Pin::new_unchecked(&mut x) };"
        )
        self.assertEqual(mod.audit_rust_source(P, src), [])

    def test_comment_and_string_mentions_ignored(self):
        src = '// Pin::new_unchecked is banned here\nlet s = "map_unchecked_mut";'
        self.assertEqual(mod.audit_rust_source(P, src), [])


class AssertUnwindSafeTest(unittest.TestCase):
    def test_unjustified_flagged(self):
        bad = mod.audit_rust_source(P, "catch_unwind(AssertUnwindSafe(|| f()))")
        self.assertEqual(len(bad), 1)
        self.assertIn("#25959", bad[0])

    def test_file_level_justification_passes(self):
        src = (
            "// UnwindSafe justification: state discarded on Err.\n"
            "catch_unwind(AssertUnwindSafe(|| f()))\n"
            "catch_unwind(AssertUnwindSafe(|| g()))"
        )
        self.assertEqual(mod.audit_rust_source(P, src), [])

    def test_import_and_tests_exempt(self):
        self.assertEqual(
            mod.audit_rust_source(P, "use std::panic::AssertUnwindSafe;"), []
        )
        self.assertEqual(
            mod.audit_rust_source(
                Path("pkgs/x/tests/t.rs"), "catch_unwind(AssertUnwindSafe(|| f()))"
            ),
            [],
        )


class DiscriminantTest(unittest.TestCase):
    def test_transmute_discriminant_flagged(self):
        bad = mod.audit_rust_source(
            P, "let n: u8 = unsafe { transmute(discriminant(&e)) };"
        )
        # 'discriminant' lowercase is the fn; the type name is banned:
        bad2 = mod.audit_rust_source(
            P, "let n: u8 = unsafe { transmute::<Discriminant<E>, u8>(d) };"
        )
        self.assertEqual(len(bad2), 1)
        self.assertIn("#25883", bad2[0])
        self.assertEqual(bad, [])

    def test_equality_comparison_passes(self):
        src = "if discriminant(&a) == discriminant(&b) {}"
        self.assertEqual(mod.audit_rust_source(P, src), [])


class VirtualWorkspaceTest(unittest.TestCase):
    def test_missing_resolver_flagged(self):
        bad, _ = mod.audit_cargo_toml(
            Path("pkgs/x/Cargo.toml"), '[workspace]\nmembers = ["a"]\n'
        )
        self.assertEqual(len(bad), 1)
        self.assertIn("#26478", bad[0])

    def test_resolver_2_passes_3_warns(self):
        ok, warn = mod.audit_cargo_toml(
            Path("pkgs/x/Cargo.toml"), '[workspace]\nresolver = "2"\nmembers = []\n'
        )
        self.assertEqual((ok, warn), ([], []))
        ok, warn = mod.audit_cargo_toml(
            Path("pkgs/x/Cargo.toml"), '[workspace]\nresolver = "3"\nmembers = []\n'
        )
        self.assertEqual(ok, [])
        self.assertEqual(len(warn), 1)

    def test_package_workspace_and_subtables_exempt(self):
        ok, _ = mod.audit_cargo_toml(
            Path("pkgs/x/Cargo.toml"), '[package]\nname = "x"\n[workspace]\n'
        )
        self.assertEqual(ok, [])
        ok, _ = mod.audit_cargo_toml(
            Path("pkgs/x/Cargo.toml"), '[workspace.package]\nedition = "2024"\n'
        )
        self.assertEqual(ok, [])


class TreeAuditTest(unittest.TestCase):
    def test_tree_counts_and_exclusions(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "pkgs/a/src").mkdir(parents=True)
            (root / "pkgs/a/src/lib.rs").write_text(
                "catch_unwind(AssertUnwindSafe(|| f()))"
            )
            (root / "pkgs/a/Cargo.toml").write_text("[workspace]\nmembers = []\n")
            (root / "pkgs/vendor/b").mkdir(parents=True)
            (root / "pkgs/vendor/b/lib.rs").write_text("Pin::new_unchecked(&mut x)")
            violations, _, counts = mod.audit_tree(root)
            self.assertEqual(counts, {"rs": 1, "cargo": 1})
            self.assertEqual(len(violations), 2)


if __name__ == "__main__":
    unittest.main()
