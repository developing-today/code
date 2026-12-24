import sys, unittest

sys.path.insert(0, "scripts")
from pg_archive_cleanup_guard import (
    archive_suffix,
    cleanup_extension,
    check_pair,
    check_runbook,
)

ARCH = "gzip -c %p > /wal_archive/%f.gz"
CLEAN = "pg_archivecleanup -x .gz /wal_archive %r"


class T(unittest.TestCase):
    def test_suffix_and_extension_parsed(self):
        self.assertEqual(archive_suffix(ARCH), ".gz")
        self.assertEqual(cleanup_extension(CLEAN), ".gz")
        self.assertIsNone(archive_suffix("cp %p /wal_archive/%f"))

    def test_matching_pair_clean(self):
        self.assertEqual(check_pair(ARCH, CLEAN), [])

    def test_missing_strip_extension(self):
        self.assertTrue(
            any(
                "grows without bound" in m
                for _, m in check_pair(ARCH, "pg_archivecleanup /wal_archive %r")
            )
        )

    def test_strip_without_compression(self):
        self.assertTrue(
            any(
                "do not exist" in m
                for _, m in check_pair("cp %p /wal_archive/%f", CLEAN)
            )
        )

    def test_extension_mismatch(self):
        self.assertTrue(
            any(
                "mismatch" in m
                for _, m in check_pair("zstd %p -o /wal_archive/%f.zst", CLEAN)
            )
        )

    def test_placeholders_required(self):
        self.assertTrue(
            any("%p" in m for _, m in check_pair("gzip x > /a/%f.gz", CLEAN))
        )
        self.assertTrue(
            any(
                "%r" in m
                for _, m in check_pair(ARCH, "pg_archivecleanup -x .gz /wal_archive")
            )
        )

    def test_extension_needs_dot(self):
        self.assertTrue(
            any(
                "leading dot" in m
                for _, m in check_pair(ARCH, "pg_archivecleanup -x gz /wal_archive %r")
            )
        )

    def test_runbook_needs_dry_run(self):
        book = (
            "archive_command = 'gzip -c %p > /wal_archive/%f.gz'\n"
            "archive_cleanup_command = "
            "'pg_archivecleanup -x .gz /wal_archive %r'\n"
        )
        self.assertTrue(any("dry-run" in m for _, m in check_runbook(book)))
        self.assertEqual(
            check_runbook(book + "# pg_archivecleanup -n -x .gz /wal_archive %r\n"), []
        )


if __name__ == "__main__":
    unittest.main()
