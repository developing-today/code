import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from proc_macro_hygiene_audit import audit_source, audit_workspace

GOOD = (
    "#[proc_macro_derive(Foo)]\npub fn f(_: TokenStream) -> TokenStream "
    "{ quote!(::core::option::Option::None).into() }"
)


class ProcMacroHygieneTest(unittest.TestCase):
    def test_absolute_paths_ok(self):
        self.assertEqual(audit_source("m/src/lib.rs", GOOD), [])

    def test_bare_core_flagged(self):
        src = (
            "#[proc_macro]\npub fn f(_: T) -> T { quote!(core::option::Option::None) }"
        )
        self.assertEqual(len(audit_source("m/src/lib.rs", src)), 1)

    def test_bare_std_flagged_with_line(self):
        src = "#[proc_macro_attribute]\npub fn f(_: T) -> T {\n quote!(std::vec::Vec::new()) }"
        f = audit_source("m/src/lib.rs", src)
        self.assertEqual(len(f), 1)
        self.assertIn(":3:", f[0])

    def test_non_macro_file_ignored(self):
        self.assertEqual(
            audit_source("a/src/main.rs", "fn main() { std::process::exit(0) }"), []
        )

    def test_panic_without_compile_error(self):
        src = '#[proc_macro]\npub fn f(_: T) -> T { panic!("bad") }'
        self.assertEqual(len(audit_source("m/src/lib.rs", src)), 1)

    def test_panic_with_compile_error_ok(self):
        src = (
            "#[proc_macro]\npub fn f(_: T) -> T { "
            'quote!(::core::compile_error!("bad")) }'
        )
        self.assertEqual(audit_source("m/src/lib.rs", src), [])

    def test_call_site_only_flagged(self):
        src = (
            '#[proc_macro]\npub fn f(_: T) -> T { Ident::new("x", Span::call_site()) }'
        )
        self.assertEqual(len(audit_source("m/src/lib.rs", src)), 1)

    def test_workspace_aggregates(self):
        self.assertEqual(
            len(
                audit_workspace(
                    {
                        "m/src/lib.rs": GOOD,
                        "n/src/lib.rs": "#[proc_macro]\n"
                        "pub fn g(_: T) -> T { panic!() }",
                    }
                )
            ),
            1,
        )


if __name__ == "__main__":
    unittest.main()
