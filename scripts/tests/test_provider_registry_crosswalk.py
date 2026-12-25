import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from provider_registry_crosswalk import crosswalk, render

SEM = {("p", "cap"): {"classification": "stable", "summary": "s"}}


class T(unittest.TestCase):
    def test_ok(self):
        rows, errs = crosswalk([("p", "cap")], SEM)
        self.assertEqual(errs, [])
        self.assertEqual(len(rows), 1)

    def test_missing(self):
        self.assertTrue(crosswalk([("p", "cap")], {})[1])

    def test_surplus(self):
        self.assertTrue(crosswalk([], SEM)[1])

    def test_duplicate(self):
        self.assertTrue(crosswalk([("p", "cap"), ("p", "cap")], SEM)[1])

    def test_unclassified(self):
        self.assertTrue(
            crosswalk(
                [("p", "cap")], {("p", "cap"): {"classification": "?", "summary": "s"}}
            )[1]
        )

    def test_missing_summary(self):
        self.assertTrue(
            crosswalk([("p", "cap")], {("p", "cap"): {"classification": "stable"}})[1]
        )

    def test_errors_yield_no_rows(self):
        self.assertEqual(crosswalk([("p", "cap")], {})[0], [])

    def test_sorted_render(self):
        sem = dict(SEM)
        sem[("a", "z")] = {"classification": "experimental", "summary": "t"}
        rows, _ = crosswalk([("p", "cap"), ("a", "z")], sem)
        self.assertTrue(render(rows).splitlines()[0].startswith("| a |"))


if __name__ == "__main__":
    unittest.main()
