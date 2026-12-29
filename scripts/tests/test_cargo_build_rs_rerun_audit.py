import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from cargo_build_rs_rerun_audit import audit_build_rs, pipeline_schedule  # noqa: E402


def codes(result):
    return {f["code"] for f in result["findings"]}


class RerunAuditTest(unittest.TestCase):
    def test_default_invalidation(self):
        r = audit_build_rs('fn main() { let _ = std::env::var("HOME"); }')
        self.assertTrue(r["default"])
        self.assertEqual(codes(r), {"default-invalidation"})

    def test_declared_env_and_file_clean(self):
        src = (
            'println!("cargo::rerun-if-changed=proto");\n'
            'println!("cargo::rerun-if-env-changed=PROTOC");\n'
            'let _ = std::env::var("PROTOC");\n'
            'let _ = include_str!("proto/api.proto");'
        )
        self.assertEqual(audit_build_rs(src)["findings"], [])

    def test_undeclared_env_goes_stale(self):
        src = (
            'println!("cargo::rerun-if-changed=proto");\n'
            'let _ = std::env::var("PROTOC");'
        )
        self.assertIn("undeclared-env", codes(audit_build_rs(src)))

    def test_undeclared_file(self):
        src = (
            'println!("cargo::rerun-if-env-changed=X");\n'
            'let _ = std::fs::read("data/table.bin");'
        )
        self.assertIn("undeclared-file", codes(audit_build_rs(src)))

    def test_legacy_directive_flagged(self):
        src = 'println!("cargo:rerun-if-changed=proto");'
        self.assertIn("legacy-directive", codes(audit_build_rs(src)))

    def test_broad_watch(self):
        src = 'println!("cargo::rerun-if-changed=src");'
        self.assertIn("broad-watch", codes(audit_build_rs(src)))

    def test_pipeline_waits_for_rmeta_not_rlib(self):
        sched = pipeline_schedule(
            {
                "a": {"deps": [], "meta": 2, "codegen": 10},
                "b": {"deps": ["a"], "meta": 1, "codegen": 1},
                "c": {"deps": ["b"], "meta": 1, "codegen": 5},
            }
        )
        self.assertEqual(sched["b"]["start"], 2)
        self.assertEqual(sched["c"]["start"], 3)
        self.assertEqual(sched["a"]["done"], 12)
        with self.assertRaises(ValueError):
            pipeline_schedule({"x": {"deps": ["x"], "meta": 1, "codegen": 1}})


if __name__ == "__main__":
    unittest.main()
