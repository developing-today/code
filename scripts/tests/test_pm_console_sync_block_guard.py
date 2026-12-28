import sys, unittest

sys.path.insert(0, "scripts")
from pm_console_sync_block_guard import SyncBlock, validate

S = dict(redeploy_after_ff_only=True)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([SyncBlock("amd", **S)]), [])

    def test_unpushed(self):
        self.assertTrue(
            any(
                "unpushed" in x
                for x in validate([SyncBlock("amd", unpushed_local_commits=1, **S)])
            )
        )

    def test_sync_age_escalation(self):
        self.assertTrue(
            any(
                "without escalation" in x
                for x in validate(
                    [SyncBlock("amd", sync_failing=True, sync_failure_age_min=330, **S)]
                )
            )
        )

    def test_sync_age_escalated_ok(self):
        self.assertEqual(
            validate(
                [
                    SyncBlock(
                        "amd",
                        sync_failing=True,
                        sync_failure_age_min=330,
                        failure_escalated=True,
                        **S,
                    )
                ]
            ),
            [],
        )

    def test_sync_young_ok(self):
        self.assertEqual(
            validate(
                [SyncBlock("amd", sync_failing=True, sync_failure_age_min=10, **S)]
            ),
            [],
        )

    def test_stale_masked(self):
        self.assertTrue(
            any(
                "stale-deploy" in x
                for x in validate(
                    [
                        SyncBlock(
                            "amd",
                            host_seen_fresh=True,
                            deployed_version_stale=True,
                            **S,
                        )
                    ]
                )
            )
        )

    def test_stale_named_ok(self):
        self.assertEqual(
            validate(
                [
                    SyncBlock(
                        "amd",
                        host_seen_fresh=True,
                        deployed_version_stale=True,
                        stale_named=True,
                        **S,
                    )
                ]
            ),
            [],
        )

    def test_redeploy_gate(self):
        self.assertTrue(any("fast-forward" in x for x in validate([SyncBlock("amd")])))


if __name__ == "__main__":
    unittest.main()
