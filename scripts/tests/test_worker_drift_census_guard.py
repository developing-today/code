import sys, unittest, copy

sys.path.insert(0, "scripts")
import worker_drift_census_guard as g


class T(unittest.TestCase):
    def v(self, mut):
        r = copy.deepcopy(g.GOOD)
        mut(r)
        return g.validate(r)

    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_stale(self):
        self.assertEqual(
            self.v(lambda r: r.update(census_age_hours=30)),
            ["census-stale-or-unmeasured"],
        )

    def test_unmeasured(self):
        self.assertEqual(
            self.v(lambda r: r.pop("census_age_hours")), ["census-stale-or-unmeasured"]
        )

    def test_drift_unfiled(self):
        self.assertEqual(
            self.v(lambda r: r.update(drift_issues_filed=[])), ["drift-unfiled-beta"]
        )

    def test_manual_path(self):
        self.assertEqual(
            self.v(lambda r: r["workers"][0].update(manual_deploy_path=True)),
            ["manual-deploy-path-alpha"],
        )

    def test_unreported(self):
        self.assertEqual(
            self.v(lambda r: r["workers"][0].update(reports_commit=False)),
            ["commit-unreported-alpha"],
        )

    def test_missing_commit(self):
        self.assertEqual(
            self.v(lambda r: r["workers"][0].update(deployed_commit="")),
            ["deployed-commit-missing-alpha"],
        )

    def test_duplicate_and_empty(self):
        self.assertEqual(
            self.v(lambda r: r["workers"].append(dict(r["workers"][0]))),
            ["duplicate-worker-alpha"],
        )
        self.assertEqual(self.v(lambda r: r.update(workers=[])), ["workers-missing"])


if __name__ == "__main__":
    unittest.main()
