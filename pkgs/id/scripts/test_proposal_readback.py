"""Oracle: exact one-to-one source identity survives reordering and repeated reads."""

import csv
import io
import itertools
import json
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import tempfile
import unittest

from proposal_readback import REPO, main, prepare, report


def source(batch, item, title):
    return {"batch": batch, "item": item, "title": title, "proposal": f"Test {title}."}


def issue(p, number):
    return dict(title=p.title, body=p.body, state="open", number=number,
                html_url=f"https://github.com/{REPO}/issues/{number}")


class Readback(unittest.TestCase):
    def setUp(self):
        self.rows = [source("20788-b5", 15, "Storage"), source("21513-b5", 15, "Cache"),
                     source("20788-b7", 5, "Simulation")]
        self.items = prepare(self.rows)
        self.reads = [issue(p, i + 1) for i, p in enumerate(self.items)]

    def test_all_interleavings_and_exact_retries(self):
        expected = report(self.items, self.reads)
        self.assertTrue(expected["ok"])
        for rows in itertools.permutations(self.rows):
            items = prepare([*rows, rows[0]])
            for reads in itertools.permutations(self.reads):
                self.assertEqual(report(items, [reads[1], *reads]), expected)

    def test_swapped_title_or_partial_body_cannot_pass(self):
        for field in ("title", "body"):
            for order in itertools.permutations(range(3)):
                reads = [dict(row, **{field: self.reads[i][field]})
                         for i, row in zip(order, self.reads)]
                self.assertEqual(report(self.items, reads)["ok"], order == (0, 1, 2))
        a, b, c = self.reads
        changed = a["body"].replace("Test Storage.", "Test Simulation.")
        self.assertFalse(report(self.items, [dict(a, body=changed), b, c])["ok"])

    def test_swapped_packet_is_held_even_before_filing(self):
        # Shape of the December title/body mismatch, with synthetic prose.
        row = dict(self.rows[0], proposal="15. Browser recovery\n* title: Storage\n* story: #20788")
        self.assertTrue(report(prepare([row]))["ok"])
        items = prepare([dict(row, title="Simulation")])
        for reads in (None, [issue(items[0], 1)]):
            held = report(items, reads)
            self.assertFalse(held["ok"])
            self.assertEqual(held["items"][0]["review"], ["embedded-title-mismatch"])

    def test_title_is_not_an_identity(self):
        same = prepare([*self.rows, source("20788-b10", 1, "STOR age!")])
        self.assertFalse(report(same)["ok"])
        self.assertFalse(report(same, [*self.reads, issue(same[0], 9)])["ok"])
        with self.assertRaises(ValueError):
            prepare([*self.rows, dict(self.rows[0], proposal="A later edit")])

    def test_missing_extra_closed_reused_and_cross_repo_numbers(self):
        a, b, c = self.reads
        for reads in ([], [a, b], [a, b, c, issue(self.items[0], 9)],
                      [a, b, issue(self.items[2], 1)], [a, b, dict(c, state="closed")],
                      [a, b, c, dict(c, body="legacy")], [a, b, dict(c, pull_request={})],
                      [a, b, dict(c, html_url="https://github.com/elsewhere/code/issues/3")]):
            self.assertFalse(report(self.items, reads)["ok"])

    def test_only_a_complete_pm_footer_can_be_appended(self):
        a, b, c = self.reads
        footer = '\n\n<!-- pm-metadata:start -->\n```json\n{"pm_meta":1}\n```\n<!-- pm-metadata:end -->\n'
        for tail in [footer, footer + "edited", footer + footer, " " + footer, footer[:-6]]:
            reads = [a, b, dict(c, body=c["body"] + tail)]
            self.assertEqual(report(self.items, reads)["ok"], tail == footer)

    def test_frozen_review_joins_every_conflict_once(self):
        # Oracle: December census keys and inventory, not the current issue count.
        evidence = Path(__file__).resolve().parents[1] / "book" / "research" / "evidence"
        census = json.loads((evidence / "pickup-census-2026-12-12.json").read_text(encoding="utf-8"))
        targets = {row["number"]: row for row in census["issues"]
                   if row.get("candidate_title_source") or row.get("same_title")}
        with (evidence / "proposal-review-2026-12-12.csv").open(encoding="utf-8") as file:
            ledger = list(csv.DictReader(file))
        self.assertEqual(len(ledger), 64)
        self.assertEqual({int(r["issue"]) for r in ledger}, set(targets))
        self.assertEqual(len({r["title_source"] for r in ledger}), 61)
        self.assertEqual(len({r["filed_source"] for r in ledger}), 49)
        inventory = (evidence.parent / "idea-inventory.toml").read_text(encoding="utf-8")
        for row in ledger:
            target = targets[int(row["issue"])]
            title = target.get("candidate_title_source") or target["filed_source"]
            self.assertEqual(row["title_source"], "/".join(map(str, title)))
            self.assertEqual(row["filed_source"], "/".join(map(str, target["filed_source"])))
            self.assertEqual(row["body_heading_issue"], str(target.get("body_title_matches_issue", "")))
            self.assertEqual(row["same_title_issue"], str(target.get("same_title", [""])[0]))
            self.assertEqual(row["comparison"], "copy" if target.get("same_proposal_text")
                             else "chain" if target.get("candidate_title_source") else "same")
            for idea in row["title_ideas"].split():
                self.assertIn(idea, inventory)

    def test_real_command_and_bad_inputs(self):
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            p = Path(tmp) / "p.json"
            r = Path(tmp) / "r.json"
            p.write_text(json.dumps(self.rows))
            r.write_text(json.dumps(self.reads))
            args = ["verify", str(p), str(r)]
            self.assertEqual(main(["prepare", str(p)]), 0)
            self.assertEqual(main(args), 0)
            r.write_text("[]")
            self.assertEqual(main(args), 1)
            for bad in [args + ["extra"], args + ["--oops"], args[:-1]]:
                with self.assertRaises(SystemExit) as error:
                    main(bad)
                self.assertEqual(error.exception.code, 2)
            for invalid in ["[]", '[{"item":1,"item":2}]', "{}", json.dumps([dict(self.rows[0], item=True)])]:
                p.write_text(invalid)
                with self.assertRaises(SystemExit) as error:
                    main(args)
                self.assertEqual(error.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
