import sys, unittest

sys.path.insert(0, "scripts")
from pg_restore_guard import check_command, check_runbook


class T(unittest.TestCase):
    def test_good_parallel(self):
        self.assertEqual(
            check_command("pg_restore -j 4 --exit-on-error -F custom -d appdb a.dump"),
            [],
        )

    def test_exit_on_error_required(self):
        self.assertTrue(
            any(
                "exit-on-error" in m
                for _, m in check_command("pg_restore -d appdb a.dump")
            )
        )

    def test_jobs_single_transaction_exclusive(self):
        self.assertTrue(
            any(
                "mutually exclusive" in m
                for _, m in check_command("pg_restore -j 4 -1 --exit-on-error a.dump")
            )
        )

    def test_jobs_plain_format_rejected(self):
        self.assertTrue(
            any(
                "seekable" in m
                for _, m in check_command(
                    "pg_restore -j 4 -F plain --exit-on-error a.sql"
                )
            )
        )

    def test_bad_section_rejected(self):
        self.assertTrue(
            any(
                "section" in m
                for _, m in check_command(
                    "pg_restore --section=schema --exit-on-error a.dump"
                )
            )
        )

    def test_data_section_warns(self):
        self.assertTrue(
            any(
                "pre-data" in m
                for _, m in check_command(
                    "pg_restore --section=data --exit-on-error a.dump"
                )
            )
        )

    def test_list_with_dbname_is_noop(self):
        self.assertTrue(
            any(
                "no-op" in m
                for _, m in check_command(
                    "pg_restore -l -d appdb --exit-on-error a.dump"
                )
            )
        )

    def test_runbook_needs_analyze(self):
        book = "pg_restore -j 2 --exit-on-error -d appdb a.dump\n"
        self.assertTrue(any("ANALYZE" in m for _, m in check_runbook(book)))
        self.assertEqual(check_runbook(book + "psql -c 'ANALYZE;'\n"), [])


if __name__ == "__main__":
    unittest.main()
