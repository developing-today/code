import unittest

from sync import select_syncable


class SelectSyncableTest(unittest.TestCase):
    def test_filters_unsyncable_and_sorts(self):
        entries, skipped = select_syncable(
            [
                {"key": "b.name", "value": "x"},
                {"key": "a-name", "value": "y"},
                {"key": "user@amd", "value": "z"},
                {"key": "empty.name", "value": ""},
                {"key": "big.name", "value": "x" * 70_000},
            ]
        )
        self.assertEqual([e["name"] for e in entries], ["a-name", "b.name"])
        self.assertEqual(skipped, ["big.name", "empty.name", "user@amd"])

    def test_duplicate_names_refuse(self):
        with self.assertRaises(SystemExit):
            select_syncable(
                [
                    {"key": "a.name", "value": "1"},
                    {"key": "a.name", "value": "2"},
                ]
            )


if __name__ == "__main__":
    unittest.main()
