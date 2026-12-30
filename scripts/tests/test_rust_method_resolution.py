import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_method_resolution import (
    AmbiguousMethod,
    Method,
    NoMethod,
    candidate_order,
    resolve,
    unsized_coercion,
    ufcs,
    validate_matrix,
)


class RustMethodResolutionTests(unittest.TestCase):
    def test_inherent_before_trait(self):
        ms = [
            Method("len", "&T", "trait", "Tr"),
            Method("len", "&T", "inherent", "Vec"),
        ]
        self.assertEqual(resolve(ms, "len").owner, "Vec")

    def test_receiver_probe_order(self):
        ms = [
            Method("go", "&mut T", "inherent", "A"),
            Method("go", "value", "inherent", "A"),
            Method("go", "&T", "inherent", "A"),
        ]
        self.assertEqual(
            [m.receiver for m in candidate_order(ms, "go")], ["value", "&T", "&mut T"]
        )

    def test_deref_step_beats_probe(self):
        ms = [
            Method("go", "value", "inherent", "Inner", deref_step=1),
            Method("go", "&mut T", "trait", "Tr", deref_step=0),
        ]
        self.assertEqual(resolve(ms, "go").owner, "Tr")

    def test_ambiguous_traits(self):
        ms = [Method("go", "&T", "trait", "A"), Method("go", "&T", "trait", "B")]
        with self.assertRaises(AmbiguousMethod):
            resolve(ms, "go")

    def test_no_method(self):
        with self.assertRaises(NoMethod):
            resolve([], "go")

    def test_ufcs_forms(self):
        self.assertEqual(
            ufcs("Vec", Method("len", "&T", "trait", "Tr"), "&v"),
            "<Vec as Tr>::len(&v)",
        )
        self.assertEqual(
            ufcs("Vec", Method("len", "&T", "inherent", "Vec")), "Vec::len()"
        )

    def test_unsized_coercions(self):
        self.assertTrue(unsized_coercion("[u8; 4]", "[u8]"))
        self.assertFalse(unsized_coercion("[u8; 4]", "[u16]"))
        self.assertTrue(unsized_coercion("File", "dyn Read", impls={"Read"}))
        self.assertFalse(unsized_coercion("File", "dyn Read", impls=set()))

    def test_validate_matrix(self):
        rows = [
            {
                "methods": [Method("len", "&T", "inherent", "Vec")],
                "name": "len",
                "expect": "Vec",
            },
            {"methods": [], "name": "len", "expect": "none"},
            {
                "methods": [
                    Method("len", "&T", "trait", "A"),
                    Method("len", "&T", "trait", "B"),
                ],
                "name": "len",
                "expect": "ambiguous",
            },
        ]
        self.assertEqual(validate_matrix(rows), [])


if __name__ == "__main__":
    unittest.main()
