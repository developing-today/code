import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pg_host_qualification_guard import audit

good = {
    "data_dir_filesystem": "ext4",
    "wal_sync_method": "fdatasync",
    "pg_test_fsync": {"fdatasync": 4200},
    "pg_test_timing_ns": 42,
    "run_seconds": 30,
    "repeats": 3,
    "host_id": "h",
    "measured_at": "2026-12-24",
}


class T(unittest.TestCase):
    def test_1(self):
        assert audit(good) == []

    def test_2(self):
        assert any(
            "tmpfs" in x for x in audit({**good, "data_dir_filesystem": "tmpfs"})
        )

    def test_3(self):
        assert any(
            "did not measure" in x
            for x in audit({**good, "wal_sync_method": "open_datasync"})
        )

    def test_4(self):
        assert any(
            "floor" in x for x in audit({**good, "pg_test_fsync": {"fdatasync": 50}})
        )

    def test_5(self):
        assert any("timing" in x for x in audit({**good, "pg_test_timing_ns": 5000}))

    def test_6(self):
        assert any("shorter" in x for x in audit({**good, "run_seconds": 5}))

    def test_7(self):
        assert any("repeat" in x for x in audit({**good, "repeats": 1}))

    def test_8(self):
        assert any("host_id" in x for x in audit({**good, "host_id": None}))


if __name__ == "__main__":
    unittest.main()
