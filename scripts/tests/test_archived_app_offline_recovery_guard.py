import sys, unittest

sys.path.insert(0, "scripts")
from archived_app_offline_recovery_guard import (
    ArchivedAppOfflineRecoveryGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_clean_offline_host(self):
        self.assertTrue(
            any(
                "recovery proven on a clean mac" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=False,
                            local_bytes_not_just_ids=True,
                            rights_cleared_deps=True,
                            guest_host_abi_recorded=True,
                            two_io_examples=True,
                            documented_action_export=True,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_missing_local_bytes_not_just_ids(self):
        self.assertTrue(
            any(
                "locally available bytes distin" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=True,
                            local_bytes_not_just_ids=False,
                            rights_cleared_deps=True,
                            guest_host_abi_recorded=True,
                            two_io_examples=True,
                            documented_action_export=True,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_missing_rights_cleared_deps(self):
        self.assertTrue(
            any(
                "dependencies rights-cleared, o" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=True,
                            local_bytes_not_just_ids=True,
                            rights_cleared_deps=False,
                            guest_host_abi_recorded=True,
                            two_io_examples=True,
                            documented_action_export=True,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_missing_guest_host_abi_recorded(self):
        self.assertTrue(
            any(
                "guest/source, host ABI and int" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=True,
                            local_bytes_not_just_ids=True,
                            rights_cleared_deps=True,
                            guest_host_abi_recorded=False,
                            two_io_examples=True,
                            documented_action_export=True,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_missing_two_io_examples(self):
        self.assertTrue(
            any(
                "two known input/output example" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=True,
                            local_bytes_not_just_ids=True,
                            rights_cleared_deps=True,
                            guest_host_abi_recorded=True,
                            two_io_examples=False,
                            documented_action_export=True,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_missing_documented_action_export(self):
        self.assertTrue(
            any(
                "one documented action performe" in x
                for x in validate(
                    [
                        ArchivedAppOfflineRecoveryGuardSlice(
                            "x",
                            clean_offline_host=True,
                            local_bytes_not_just_ids=True,
                            rights_cleared_deps=True,
                            guest_host_abi_recorded=True,
                            two_io_examples=True,
                            documented_action_export=False,
                            rebuild_path_recorded=True,
                            licenses_recorded=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
