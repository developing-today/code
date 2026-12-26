import importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "open_pr_clearance_guard",
    pathlib.Path(__file__).parent.parent.joinpath("open_pr_clearance_guard.py"),
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class T(unittest.TestCase):
    def test_0(self):
        assert (
            m.audit(
                [
                    {
                        "number": 1,
                        "disposition": "merged",
                        "merge_sha": "abc",
                        "verified": True,
                    }
                ]
            )
            == []
        )

    def test_1(self):
        assert (
            m.audit(
                [
                    {
                        "number": 2,
                        "disposition": "open",
                        "task_id": 9,
                        "owner": "x",
                        "age_days": 40,
                    }
                ]
            )
            == []
        )

    def test_2(self):
        assert any(
            "without task" in x for x in m.audit([{"number": 3, "disposition": "open"}])
        )

    def test_3(self):
        assert any(
            "stale >30d" in x
            for x in m.audit(
                [{"number": 4, "disposition": "open", "task_id": 1, "age_days": 31}]
            )
        )

    def test_4(self):
        assert any(
            "draft stale" in x
            for x in m.audit(
                [
                    {
                        "number": 5,
                        "disposition": "open",
                        "task_id": 1,
                        "draft": True,
                        "age_days": 15,
                    }
                ]
            )
        )

    def test_5(self):
        assert any(
            "conflicting" in x
            for x in m.audit(
                [{"number": 6, "disposition": "open", "conflicting": True}]
            )
        )

    def test_6(self):
        assert any(
            "without merge_sha" in x
            for x in m.audit([{"number": 7, "disposition": "merged"}])
        )

    def test_7(self):
        assert any(
            "unverified" in x
            for x in m.audit(
                [
                    {
                        "number": 8,
                        "disposition": "fixed_merged",
                        "merge_sha": "a",
                        "verified": False,
                    }
                ]
            )
        )


if __name__ == "__main__":
    unittest.main()
