import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_isready_probe_contract import (
    audit_readiness_commands,
    build_probe,
    classify_exit,
    is_ready,
)


class T(unittest.TestCase):
    def test_build_canonical(self):
        self.assertEqual(
            build_probe("app", "appdb", 5),
            ["pg_isready", "-q", "-U", "app", "-d", "appdb", "-t", "5"],
        )

    def test_build_host_port(self):
        argv = build_probe("app", "db", 3, host="db.internal", port=5432)
        self.assertEqual(argv[-4:], ["-h", "db.internal", "-p", "5432"])

    def test_build_rejects_bad_timeout(self):
        for bad in (0, 61, True, "5"):
            with self.assertRaises(ValueError):
                build_probe("app", "db", bad)

    def test_build_rejects_whitespace_user(self):
        with self.assertRaises(ValueError):
            build_probe("a b", "db")

    def test_exit_meanings_distinguish_startup(self):
        self.assertEqual(classify_exit(0), "accepting")
        self.assertEqual(classify_exit(1), "rejecting")
        self.assertEqual(classify_exit(2), "unreachable")
        self.assertEqual(classify_exit(3), "no-attempt")
        self.assertTrue(is_ready(0))
        self.assertFalse(is_ready(1))

    def test_audit_good_systemd_and_container(self):
        self.assertEqual(
            audit_readiness_commands(
                [
                    "ExecStartPre=/usr/bin/pg_isready -q -U app -d appdb -t 5",
                    ["pg_isready", "-q", "-U", "app", "-d", "db", "-t", "2"],
                ]
            ),
            [],
        )

    def test_audit_rejects_psql_and_tcp(self):
        e = audit_readiness_commands(["psql -U app -c 'select 1'", "nc -z db 5432"])
        self.assertTrue(any("psql" in x for x in e))
        self.assertTrue(any("nc" in x for x in e))

    def test_audit_requires_quiet_user_db_timeout(self):
        e = audit_readiness_commands(["pg_isready -h db"])
        joined = " ".join(e)
        for needle in ("-q", "user", "dbname", "timeout"):
            self.assertIn(needle, joined)

    def test_audit_timeout_bounds(self):
        e = audit_readiness_commands(["pg_isready -q -U a -d d -t 999"])
        self.assertTrue(any("[1, 60]" in x for x in e))


if __name__ == "__main__":
    unittest.main()
