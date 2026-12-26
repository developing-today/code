import sys, unittest

sys.path.insert(0, "scripts")
from native_shell_ga_release_guard import (
    NativeShellGaReleaseGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_installable_per_target(self):
        self.assertTrue(
            any(
                "installable artifacts produced" in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=False,
                            fleet_release_channels=True,
                            conformance_blocks_release=True,
                            behavioral_checks_block=True,
                            ga_bar_ruling_applied=True,
                            slice_deps_named=True,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_missing_fleet_release_channels(self):
        self.assertTrue(
            any(
                "artifacts built and released t" in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=True,
                            fleet_release_channels=False,
                            conformance_blocks_release=True,
                            behavioral_checks_block=True,
                            ga_bar_ruling_applied=True,
                            slice_deps_named=True,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_missing_conformance_blocks_release(self):
        self.assertTrue(
            any(
                "conformance suite runs in the " in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=True,
                            fleet_release_channels=True,
                            conformance_blocks_release=False,
                            behavioral_checks_block=True,
                            ga_bar_ruling_applied=True,
                            slice_deps_named=True,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_missing_behavioral_checks_block(self):
        self.assertTrue(
            any(
                "behavioral completion checks r" in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=True,
                            fleet_release_channels=True,
                            conformance_blocks_release=True,
                            behavioral_checks_block=False,
                            ga_bar_ruling_applied=True,
                            slice_deps_named=True,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_missing_ga_bar_ruling_applied(self):
        self.assertTrue(
            any(
                "GA support bar applied as rule" in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=True,
                            fleet_release_channels=True,
                            conformance_blocks_release=True,
                            behavioral_checks_block=True,
                            ga_bar_ruling_applied=False,
                            slice_deps_named=True,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_missing_slice_deps_named(self):
        self.assertTrue(
            any(
                "blocking slice dependencies na" in x
                for x in validate(
                    [
                        NativeShellGaReleaseGuardSlice(
                            "x",
                            installable_per_target=True,
                            fleet_release_channels=True,
                            conformance_blocks_release=True,
                            behavioral_checks_block=True,
                            ga_bar_ruling_applied=True,
                            slice_deps_named=False,
                            evidence_recorded=True,
                            gaps_filed_linked=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
