import importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "canonical_store_cutover_guard",
    pathlib.Path(__file__).parent.parent.joinpath("canonical_store_cutover_guard.py"),
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class T(unittest.TestCase):
    def test_0(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert m.audit(ok) == []

    def test_1(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any("no replacement" in x for x in m.audit({}))

    def test_2(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any(
            "equals source" in x
            for x in m.audit({"replacement_target": "a", "source": "a"})
        )

    def test_3(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any(
            "verified backup" in x for x in m.audit(dict(ok, backup_verified=False))
        )

    def test_4(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any("rollback" in x for x in m.audit(dict(ok, rollback_plan=False)))

    def test_5(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any("row count" in x for x in m.audit(dict(ok, row_count_target=9)))

    def test_6(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any("before cutover" in x for x in m.audit(dict(ok, cutover_done=False)))

    def test_7(self):
        ok = {
            "replacement_target": "d1",
            "source": "turso",
            "cutover_done": True,
            "backup_verified": True,
            "rollback_plan": True,
            "row_count_source": 10,
            "row_count_target": 10,
            "laptop_off_drill_passed": True,
        }
        assert any("laptop on" in x for x in m.audit(dict(ok, laptop_was_on=True)))


if __name__ == "__main__":
    unittest.main()
