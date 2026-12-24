import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_coverage_pipeline_guard import audit_pipeline

GOOD = (
    "rm -f *.profraw\n"
    "RUSTFLAGS='-C instrument-coverage' "
    "LLVM_PROFILE_FILE='cov/default_%m_%p.profraw' cargo test\n"
    "llvm-profdata merge -sparse cov/*.profraw -o cov.profdata\n"
    "llvm-cov report --instr-profile=cov.profdata "
    "--ignore-filename-regex='/.cargo/registry/'\n")


class CoverageTests(unittest.TestCase):
    def test_good_pipeline_clean(self):
        self.assertEqual(audit_pipeline(
            GOOD, rustc_llvm="19", tools_llvm="19"), [])

    def test_not_instrumented_and_profile_unset(self):
        got = audit_pipeline("cargo test\n")
        self.assertIn("coverage-not-instrumented", got)
        self.assertIn("coverage-profile-file-unset", got)

    def test_shared_profile_file_flagged(self):
        got = audit_pipeline(GOOD.replace("cov/default_%m_%p.profraw",
                                          "default.profraw"))
        self.assertIn("coverage-profile-file-no-module-id", got)
        self.assertIn("coverage-profile-file-no-pid", got)

    def test_merge_missing_and_not_sparse(self):
        self.assertIn("coverage-profdata-merge-missing",
                      audit_pipeline(GOOD.replace(
                          "llvm-profdata merge -sparse cov/*.profraw "
                          "-o cov.profdata\n", "")))
        self.assertIn("coverage-profdata-merge-not-sparse",
                      audit_pipeline(GOOD.replace("merge -sparse",
                                                  "merge")))

    def test_report_before_merge(self):
        lines = GOOD.splitlines(True)
        swapped = "".join(lines[:2] + [lines[3], lines[2]])
        self.assertIn("coverage-report-before-merge",
                      audit_pipeline(swapped))

    def test_registry_not_filtered(self):
        got = audit_pipeline(GOOD.replace(
            " --ignore-filename-regex='/.cargo/registry/'", ""))
        self.assertIn("coverage-registry-not-filtered", got)

    def test_llvm_version_skew(self):
        self.assertIn("coverage-llvm-version-skew", audit_pipeline(
            GOOD, rustc_llvm="19", tools_llvm="18"))
        self.assertNotIn("coverage-llvm-version-skew",
                         audit_pipeline(GOOD, rustc_llvm="19"))

    def test_coverage_off_needs_feature_gate(self):
        self.assertIn("coverage-off-without-feature-gate",
                      audit_pipeline(GOOD + "#[coverage(off)]\n"))
        self.assertNotIn("coverage-off-without-feature-gate",
                         audit_pipeline(
                             GOOD + "#![feature(coverage_attribute)]\n"
                             "#[coverage(off)]\n"))


if __name__ == "__main__":
    unittest.main()
