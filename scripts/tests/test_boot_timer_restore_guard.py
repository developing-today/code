import sys, unittest

sys.path.insert(0, "scripts")
import boot_timer_restore_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate({**g.GOOD, **{}}), [])

    def test_required_disabled(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    **{
                        "required_timers": [
                            {"name": "a.timer", "enabled": False, "active": False}
                        ]
                    },
                }
            ),
            ["required-timer-not-enabled:a.timer"],
        )

    def test_required_inactive(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    **{
                        "required_timers": [
                            {"name": "a.timer", "enabled": True, "active": False}
                        ]
                    },
                }
            ),
            ["required-timer-not-active:a.timer"],
        )

    def test_retired_resurrected(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    **{
                        "retired_timers": [
                            {"name": "old.timer", "enabled": True, "active": False}
                        ]
                    },
                }
            ),
            ["retired-timer-resurrected:old.timer"],
        )

    def test_bad_order(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"restore_order": "ensure-last"}}),
            ["restore-order-unsafe"],
        )

    def test_tmp_staging(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"staging_path": "/tmp/lane"}}),
            ["staging-on-tmpfs"],
        )

    def test_cap_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"staging_cap_bytes": 3000000000}}),
            ["staging-cap-over-bound"],
        )

    def test_prune_unlanded(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"prune_unlanded_staging": True}}),
            ["prune-may-delete-unlanded"],
        )

    def test_required_and_retired_conflict(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    "retired_timers": [
                        {"name": "autocommit.timer", "enabled": False, "active": False}
                    ],
                }
            ),
            ["timer-both-required-and-retired:autocommit.timer"],
        )

    def test_good_matches_init_sh_restored_backup_timers(self):
        import pathlib, re

        init_sh = (
            pathlib.Path(__file__).resolve().parents[2] / "scripts" / "muse" / "init.sh"
        ).read_text(encoding="utf-8")
        restored = set(
            re.findall(
                r"systemctl is-active --quiet (sandbox-(?:state|home)-backup\.timer)",
                init_sh,
            )
        )
        self.assertEqual(
            restored, {"sandbox-state-backup.timer", "sandbox-home-backup.timer"}
        )
        req_names = {t["name"] for t in g.GOOD["required_timers"]}
        ret_names = {t["name"] for t in g.GOOD["retired_timers"]}
        self.assertTrue(restored.issubset(req_names))
        self.assertTrue(restored.isdisjoint(ret_names))


if __name__ == "__main__":
    unittest.main()
