import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from postcard_serde_hygiene_lint import evaluate


def codes(*a, **kw):
    return {f["code"] for f in evaluate(*a, **kw)}


OK = {
    "dependencies": {
        "postcard": {"version": "1", "default-features": False},
        "serde": {"version": "1", "default-features": False, "features": ["derive"]},
    }
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate(OK, sequence_bounds={"items": 4096}), [])

    def test_shorthand_keeps_defaults(self):
        self.assertEqual(
            codes({"dependencies": {"postcard": "1"}}), {"dep-default-features-enabled"}
        )

    def test_table_without_opt_out(self):
        m = {"dependencies": {"serde": {"version": "1", "features": ["derive"]}}}
        self.assertEqual(codes(m), {"dep-default-features-enabled"})

    def test_binary_may_keep_defaults(self):
        self.assertEqual(
            evaluate({"dependencies": {"serde": "1"}}, is_library=False), []
        )

    def test_std_features_in_no_std(self):
        m = {
            "dependencies": {
                "serde": {
                    "version": "1",
                    "default-features": False,
                    "features": ["derive", "std"],
                }
            }
        }
        self.assertEqual(codes(m), {"dep-std-features-in-no-std"})

    def test_workspace_inheritance_unknown(self):
        m = {"dependencies": {"postcard": {"workspace": True}}}
        self.assertEqual(codes(m), {"dep-features-inherited-unknown"})

    def test_unbounded_and_oversized_sequences(self):
        self.assertEqual(
            codes(OK, sequence_bounds={"a": None}), {"sequence-length-unbounded"}
        )
        self.assertEqual(
            codes(OK, sequence_bounds={"a": 2**32}), {"sequence-bound-exceeds-u32"}
        )
        self.assertEqual(evaluate(OK, sequence_bounds={"a": 2**32 - 1}), [])

    def test_invalid_bound(self):
        self.assertEqual(
            codes(OK, sequence_bounds={"a": -1}), {"sequence-bound-invalid"}
        )


if __name__ == "__main__":
    unittest.main()
