import copy
import unittest

from hatch_home_plan import PlanError, missing, seal


def repo(symbol):
    return {"id": symbol * 64, "chunker_polynomial": "fixture"}


def snap(symbol, scope):
    return {
        "id": symbol * 64,
        "tree": "e" * 64,
        "hostname": "fixture",
        "paths": ["/home/hatch/" + scope],
        "tags": ["sandbox-home"],
        "time": "2026-12-27T10:37:33.637881929Z",
    }


class PlanTest(unittest.TestCase):
    def setUp(self):
        self.source = repo("a")
        self.archive = repo("b")
        self.rows = [snap("1", "one"), snap("2", "two")]
        self.manifest = seal(self.source, self.archive, self.rows, 2)

    def pending(self, out, rows=None):
        return missing(
            self.manifest,
            self.source,
            self.archive,
            self.rows if rows is None else rows,
            out,
        )

    def test_resume_and_lineage(self):
        first = dict(self.rows[0], id="3" * 64, original="1" * 64)
        self.assertEqual(self.pending([first]), ["2" * 64])
        second = dict(self.rows[1], id="4" * 64, original="2" * 64)
        self.assertEqual(self.pending([second, first]), [])

    def test_archive_rejects_pseudoequivalent_rows(self):
        row = self.rows[0]
        for mutation in (
            dict(row, id="3" * 64),
            dict(row, id="3" * 64, original=row["id"], hostname="other"),
            dict(row, id="3" * 64, original=row["id"], paths=["/home/hatch/different"]),
            dict(
                row,
                id="3" * 64,
                original=row["id"],
                time=row["time"].replace("1929", "1928"),
            ),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(PlanError):
                self.pending([mutation])

    def test_drift_and_other_repository_fail(self):
        with self.assertRaises(PlanError):
            self.pending([], self.rows[:-1])
        with self.assertRaises(PlanError):
            self.pending([], [self.rows[0], dict(self.rows[1], tree="d" * 64)])
        with self.assertRaises(PlanError):
            missing(self.manifest, self.source, repo("c"), self.rows, [])

    def test_scope_and_chunker_and_count_gates(self):
        with self.assertRaises(PlanError):
            seal(
                self.source,
                dict(self.archive, chunker_polynomial="other"),
                self.rows,
                2,
            )
        with self.assertRaises(PlanError):
            seal(self.source, self.archive, self.rows)
        with self.assertRaises(PlanError):
            seal(
                self.source,
                self.archive,
                [dict(self.rows[0], paths=["/home/hatch/../other"])],
                1,
            )

    def test_preserves_existing_original(self):
        rows = [dict(self.rows[0], original="d" * 64)]
        manifest = seal(self.source, self.archive, rows, 1)
        dest = [dict(rows[0], id="3" * 64)]
        self.assertEqual(missing(manifest, self.source, self.archive, rows, dest), [])
