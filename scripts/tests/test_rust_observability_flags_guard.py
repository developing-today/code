import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_observability_flags_guard import (ObservabilityError,
                                            audit_flags, audit_profile)

GOOD = ("-C force-frame-pointers=yes "
        "-C debuginfo=line-tables-only -C dwarf-version=5")
BENCH = {"cpu_pct": 0.4, "size_pct": 3.1}


class ObservabilityTests(unittest.TestCase):
    def test_good_flags_clean(self):
        self.assertEqual(audit_flags(GOOD, BENCH), [])

    def test_frame_pointers_unset_and_disabled(self):
        self.assertIn("observability-frame-pointers-unset",
                      audit_flags(GOOD.replace(
                          "-C force-frame-pointers=yes ", ""), BENCH))
        self.assertIn("observability-frame-pointers-disabled",
                      audit_flags(GOOD.replace("=yes", "=no"), BENCH))

    def test_debuginfo_missing_and_full(self):
        self.assertIn("observability-debuginfo-missing",
                      audit_flags(GOOD.replace("line-tables-only", "0"),
                                  BENCH))
        self.assertIn("observability-debuginfo-full-in-artifact",
                      audit_flags(GOOD.replace("line-tables-only", "full"),
                                  BENCH))

    def test_debuginfo_unknown_value(self):
        self.assertIn("observability-debuginfo-unknown-value",
                      audit_flags(GOOD.replace("line-tables-only", "lots"),
                                  BENCH))

    def test_dwarf_unpinned_and_unsupported(self):
        self.assertIn("observability-dwarf-version-unpinned",
                      audit_flags(GOOD.replace(" -C dwarf-version=5", ""),
                                  BENCH))
        self.assertIn("observability-dwarf-version-unsupported",
                      audit_flags(GOOD.replace("dwarf-version=5",
                                               "dwarf-version=3"), BENCH))

    def test_benchmark_required_and_complete(self):
        self.assertIn("observability-cost-unbenchmarked",
                      audit_flags(GOOD))
        self.assertIn("observability-benchmark-missing-size_pct",
                      audit_flags(GOOD, {"cpu_pct": 0.4}))

    def test_profile_strip_discards_symbols(self):
        profile = {"debug": "full", "strip": True,
                   "rustflags": ["-Cforce-frame-pointers=yes",
                                 "-Cdwarf-version=5"]}
        got = audit_profile(profile, BENCH)
        self.assertIn("observability-strip-discards-symbols", got)
        profile["split-debuginfo"] = "packed"
        self.assertNotIn("observability-strip-discards-symbols",
                         audit_profile(profile, BENCH))

    def test_profile_good_and_bad_type(self):
        profile = {"debug": "line-tables-only",
                   "rustflags": ["-Cforce-frame-pointers=yes",
                                 "-Cdwarf-version=4"]}
        self.assertEqual(audit_profile(profile, BENCH), [])
        with self.assertRaises(ObservabilityError):
            audit_profile("nope")


if __name__ == "__main__":
    unittest.main()
