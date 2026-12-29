import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_cumulative_stats_guard import audit


def good():
    return {
        "standby": True,
        "exporter_role": {"pg_monitor": True},
        "queries": [
            {
                "name": "db",
                "source": "pg_stat_database",
                "columns": ["checksum_failures"],
                "tracks_stats_reset": True,
            },
            {
                "name": "conf",
                "source": "pg_stat_database_conflicts",
                "columns": ["confl_lock"],
                "tracks_stats_reset": True,
            },
            {
                "name": "tbl",
                "source": "pg_stat_user_tables",
                "columns": ["n_dead_tup"],
                "tracks_stats_reset": True,
            },
        ],
        "alerts": [
            {"name": "ck", "metric": "checksum_failures", "threshold": 1},
            {"name": "sc", "metric": "standby_conflicts", "threshold": 1},
            {"name": "bloat", "metric": "n_mod_since_analyze", "threshold": 1000},
        ],
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual([], audit(good()))

    def test_checksum_not_exported(self):
        c = good()
        c["queries"] = c["queries"][1:]
        self.assertTrue(any("not exported" in x for x in audit(c)))

    def test_checksum_no_alert(self):
        c = good()
        c["alerts"] = c["alerts"][1:]
        self.assertTrue(any("no alert" in x for x in audit(c)))

    def test_checksum_threshold(self):
        c = good()
        c["alerts"][0]["threshold"] = 0
        self.assertTrue(any("threshold" in x for x in audit(c)))

    def test_standby_conflicts(self):
        c = good()
        c["queries"] = [c["queries"][0], c["queries"][2]]
        self.assertTrue(any("conflicts not" in x for x in audit(c)))

    def test_bloat_alert_required(self):
        c = good()
        c["alerts"] = c["alerts"][:2]
        self.assertTrue(any("bloat" in x for x in audit(c)))

    def test_estimated_as_exact_and_xact(self):
        c = good()
        c["alerts"].append({"name": "live", "metric": "n_live_tup", "exact": True})
        c["queries"].append(
            {
                "name": "x",
                "source": "pg_stat_xact_all_tables",
                "columns": [],
                "cumulative": True,
            }
        )
        f = audit(c)
        self.assertTrue(any("estimate" in x for x in f))
        self.assertTrue(any("per-transaction" in x for x in f))

    def test_reset_and_role(self):
        c = good()
        c["queries"][0]["tracks_stats_reset"] = False
        c["exporter_role"] = {"superuser": True}
        f = audit(c)
        self.assertTrue(any("stats_reset" in x for x in f))
        self.assertTrue(any("superuser" in x for x in f))
        self.assertTrue(audit({}))


if __name__ == "__main__":
    unittest.main()
