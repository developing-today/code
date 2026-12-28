import sys, unittest

sys.path.insert(0, "scripts")
from pm_git_sync_rebuild_receipt_guard import Receipt, validate


def base(**kw):
    d = dict(checkout="laptop-main")
    d.update(kw)
    return Receipt(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_diverged_success(self):
        self.assertTrue(
            any(
                "diverged is not updated" in x
                for x in validate([base(ahead=2, behind=3)])
            )
        )

    def test_behind_success(self):
        self.assertTrue(
            any("reported success" in x for x in validate([base(behind=1)]))
        )

    def test_local_not_preserved(self):
        self.assertTrue(
            any(
                "not preserved" in x
                for x in validate(
                    [
                        base(
                            ahead=1,
                            reported_success=False,
                            local_commits_preserved=False,
                        )
                    ]
                )
            )
        )

    def test_local_not_named(self):
        self.assertTrue(
            any(
                "must be named" in x
                for x in validate(
                    [base(ahead=1, reported_success=False, local_commits_named=False)]
                )
            )
        )

    def test_dirty_tree(self):
        self.assertTrue(
            any(
                "dirty tree must block" in x
                for x in validate([base(dirty_tree_blocks_ff=False)])
            )
        )

    def test_sha_binding(self):
        self.assertTrue(
            any(
                "bind the before/after" in x
                for x in validate([base(binds_before_after_sha=False)])
            )
        )

    def test_negative_counts(self):
        self.assertTrue(
            any(
                "cannot be negative" in x
                for x in validate([base(ahead=-1, reported_success=False)])
            )
        )


if __name__ == "__main__":
    unittest.main()
