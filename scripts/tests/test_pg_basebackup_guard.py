import sys, unittest

sys.path.insert(0, "scripts")
from pg_basebackup_guard import (
    parse_compress,
    check_command,
    check_chain,
    check_standby_prereqs,
    check_runbook,
)


class T(unittest.TestCase):
    def test_parse_compress_placement(self):
        self.assertEqual(
            parse_compress("server-zstd:level=3"), ("server", "zstd", "level=3")
        )
        self.assertEqual(parse_compress("gzip")[0], "client")

    def test_parse_compress_rejects_bad(self):
        for bad in (
            "server-brotli",
            "none:level=1",
            "gzip:level=99",
            "zstd:level=x",
            "",
        ):
            with self.assertRaises(ValueError):
                parse_compress(bad)

    def test_server_compress_needs_tar(self):
        self.assertTrue(
            any(
                "tar" in m
                for _, m in check_command(
                    "pg_basebackup -D /b -F plain --compress=server-gzip"
                )
            )
        )
        self.assertEqual(
            check_command(
                "pg_basebackup -D /b -F tar --compress=server-gzip -X stream"
            ),
            [],
        )

    def test_wal_none_needs_archiving(self):
        self.assertTrue(check_command("pg_basebackup -D /b -X none"))
        self.assertEqual(
            check_command("pg_basebackup -D /b -X none", wal_archiving=True), []
        )

    def test_incremental_none_checksums_rejected(self):
        self.assertTrue(
            any(
                "NONE" in m
                for _, m in check_command(
                    "pg_basebackup -D /b --incremental=/prev/backup_manifest "
                    "--manifest-checksums=NONE"
                )
            )
        )

    def test_chain_order(self):
        self.assertEqual(check_chain([("full", "m0"), ("incremental", "m1")]), [])
        self.assertTrue(check_chain([("incremental", "m1")]))
        self.assertTrue(check_chain([("full", "m0"), ("full", "m1")]))

    def test_standby_prereqs(self):
        self.assertEqual(
            check_standby_prereqs({"full_page_writes": "on", "wal_level": "replica"}),
            [],
        )
        self.assertEqual(
            len(
                check_standby_prereqs(
                    {"full_page_writes": "off", "wal_level": "minimal"}
                )
            ),
            2,
        )

    def test_runbook_needs_combinebackup(self):
        book = "pg_basebackup -D /b --incremental=/p/backup_manifest\n"
        self.assertTrue(any("pg_combinebackup" in m for _, m in check_runbook(book)))
        self.assertEqual(
            check_runbook(book + "pg_combinebackup /full /inc -o /out\n"), []
        )


if __name__ == "__main__":
    unittest.main()
