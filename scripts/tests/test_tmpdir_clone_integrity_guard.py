import sys, unittest

sys.path.insert(0, "scripts")
from tmpdir_clone_integrity_guard import TempClone, validate

S = dict(
    head_present=True,
    config_present=True,
    loose_refs_present=True,
    packed_refs_cover_head=True,
    age_cleaner_excludes_live_roots=True,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([TempClone("c1", **S)]), [])

    def test_missing_head(self):
        self.assertTrue(
            any(
                "HEAD" in x
                for x in validate([TempClone("c1", **{**S, "head_present": False})])
            )
        )

    def test_missing_config(self):
        self.assertTrue(
            any(
                "config" in x
                for x in validate([TempClone("c1", **{**S, "config_present": False})])
            )
        )

    def test_repair_recorded_ok(self):
        self.assertEqual(
            validate(
                [
                    TempClone(
                        "c1",
                        **{
                            **S,
                            "head_present": False,
                            "config_present": False,
                            "repair_recorded": True,
                        },
                    )
                ]
            ),
            [],
        )

    def test_no_refs(self):
        self.assertTrue(
            any(
                "packed-refs" in x
                for x in validate(
                    [
                        TempClone(
                            "c1",
                            **{
                                **S,
                                "loose_refs_present": False,
                                "packed_refs_cover_head": False,
                            },
                        )
                    ]
                )
            )
        )

    def test_cleaner_inside_git(self):
        self.assertTrue(
            any(
                "inside .git" in x
                for x in validate(
                    [TempClone("c1", **{**S, "cleaner_deletes_inside_git": True})]
                )
            )
        )

    def test_age_cleaner(self):
        self.assertTrue(
            any(
                "age-based" in x
                for x in validate(
                    [TempClone("c1", **{**S, "age_cleaner_excludes_live_roots": False})]
                )
            )
        )

    def test_staged_backup(self):
        self.assertTrue(
            any(
                "staged work" in x
                for x in validate([TempClone("c1", **{**S, "staged_work": True})])
            )
        )


if __name__ == "__main__":
    unittest.main()
