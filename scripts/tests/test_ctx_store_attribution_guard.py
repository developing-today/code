import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ctx_store_attribution_guard import StoreLogRow, validate, validate_join


def row(**kw):
    base = dict(row_id="r1", store_kind="secrets")
    base.update(kw)
    return StoreLogRow(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([row()]), [])

    def test_unknown_store(self):
        self.assertTrue(validate([row(store_kind="logs")]))

    def test_absence_representable(self):
        self.assertTrue(validate([row(context_id="")]))
        self.assertEqual(validate([row(context_id="", absence_explicit=True)]), [])

    def test_ids_only_no_secrets(self):
        self.assertTrue(validate([row(secret_material=True)]))

    def test_zero_model_cheap_hot_path(self):
        self.assertTrue(validate([row(model_involved=True)]))
        self.assertTrue(validate([row(hot_path_cheap=False)]))

    def test_join_three_legs_same_id(self):
        rows = [
            row(),
            row(row_id="r2", store_kind="queue"),
            row(row_id="r3", store_kind="atlas"),
        ]
        self.assertEqual(validate_join(rows), [])

    def test_join_missing_leg(self):
        rows = [row(), row(row_id="r2", store_kind="queue")]
        self.assertTrue(validate_join(rows))

    def test_join_disagreeing_ids(self):
        rows = [
            row(),
            row(row_id="r2", store_kind="queue", context_id="ctx-2"),
            row(row_id="r3", store_kind="atlas"),
        ]
        self.assertTrue(validate_join(rows))


if __name__ == "__main__":
    unittest.main()
