import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pg_rewind_guard import audit

good = {
    "config": {"wal_log_hints": True, "full_page_writes": True},
    "target_running": False,
    "source_major": 17,
    "target_major": 17,
    "dry_run_recorded": True,
    "write_recovery_conf": True,
    "fallback": "basebackup",
}


class T(unittest.TestCase):
    def test_1(self):
        assert audit(good) == []

    def test_2(self):
        assert any("checksums" in x for x in audit({**good, "config": {}}))

    def test_3(self):
        assert audit({**good, "config": {"data_checksums": True}}) == []

    def test_4(self):
        assert any(
            "after divergence" in x
            for x in audit(
                {
                    **good,
                    "config": {
                        "wal_log_hints": True,
                        "wal_log_hints_enabled_before_divergence": False,
                    },
                }
            )
        )

    def test_5(self):
        assert any("stopped" in x for x in audit({**good, "target_running": True}))

    def test_6(self):
        assert any("major" in x for x in audit({**good, "target_major": 16}))

    def test_7(self):
        assert any("dry-run" in x for x in audit({**good, "dry_run_recorded": False}))

    def test_8(self):
        assert any(
            "isolated primary" in x
            for x in audit({**good, "write_recovery_conf": False})
        )


if __name__ == "__main__":
    unittest.main()
