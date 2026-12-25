import sys, unittest

sys.path.insert(0, "scripts")
from fleet_file_transfer_verb_guard import (
    FleetFileTransferVerbGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_get_put_copy_verbs(self):
        self.assertTrue(
            any(
                "get, put, and copy verbs exist" in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=False,
                            any_to_any=True,
                            no_base64_json_only=True,
                            resume_supported=True,
                            size_not_capped=True,
                            authenticated_channel=True,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_missing_any_to_any(self):
        self.assertTrue(
            any(
                "transfers work any-to-any, not" in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=True,
                            any_to_any=False,
                            no_base64_json_only=True,
                            resume_supported=True,
                            size_not_capped=True,
                            authenticated_channel=True,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_missing_no_base64_json_only(self):
        self.assertTrue(
            any(
                "transfer is not base64 inside " in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=True,
                            any_to_any=True,
                            no_base64_json_only=False,
                            resume_supported=True,
                            size_not_capped=True,
                            authenticated_channel=True,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_missing_resume_supported(self):
        self.assertTrue(
            any(
                "interrupted transfers can resu" in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=True,
                            any_to_any=True,
                            no_base64_json_only=True,
                            resume_supported=False,
                            size_not_capped=True,
                            authenticated_channel=True,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_missing_size_not_capped(self):
        self.assertTrue(
            any(
                "transfer size not bounded by a" in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=True,
                            any_to_any=True,
                            no_base64_json_only=True,
                            resume_supported=True,
                            size_not_capped=False,
                            authenticated_channel=True,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_missing_authenticated_channel(self):
        self.assertTrue(
            any(
                "transfer rides the authenticat" in x
                for x in validate(
                    [
                        FleetFileTransferVerbGuardSlice(
                            "x",
                            get_put_copy_verbs=True,
                            any_to_any=True,
                            no_base64_json_only=True,
                            resume_supported=True,
                            size_not_capped=True,
                            authenticated_channel=False,
                            integrity_verified=True,
                            waiting_scripts_migrated=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
