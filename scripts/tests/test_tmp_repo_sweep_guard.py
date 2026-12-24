import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from tmp_repo_sweep_guard import assess_sweep_candidate as f


class T(unittest.TestCase):
    def base(self, **k):
        d = {"path": "/tmp/opencode/scratch", "age_hours": 200, "owner": "user"}
        d.update(k)
        return f(d, tmp_root="/tmp/opencode", known_owners=["user"])

    def test_ready(self):
        self.assertTrue(self.base()["may_delete"])

    def test_git(self):
        self.assertIn(
            "contains_repository_state", self.base(contains_git_dir=True)["findings"]
        )

    def test_head(self):
        self.assertIn(
            "contains_repository_state", self.base(has_head_or_refs=True)["findings"]
        )

    def test_young(self):
        self.assertIn("younger_than_min_age", self.base(age_hours=1)["findings"])

    def test_age_unknown(self):
        self.assertIn("age_unknown", self.base(age_hours=None)["findings"])

    def test_outside(self):
        self.assertIn(
            "outside_tmp_root", self.base(path="/home/user/git/code")["findings"]
        )

    def test_owner(self):
        self.assertIn("owner_unknown", self.base(owner=None)["findings"])

    def test_handles_symlink(self):
        r = self.base(open_handles=True, symlink=True)
        self.assertIn("open_handles_present", r["findings"])
        self.assertIn("symlink_refused", r["findings"])


if __name__ == "__main__":
    unittest.main()
