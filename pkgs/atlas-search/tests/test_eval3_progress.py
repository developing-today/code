"""The v3 evaluator must score a free-form query without logging its text."""

import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch

EVAL3_PATH = Path(__file__).resolve().parents[1] / "eval" / "eval3.py"
spec = importlib.util.spec_from_file_location("eval3", EVAL3_PATH)
eval3 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(eval3)


class EvalProgressTests(unittest.TestCase):
    def test_fts_scores_query_without_echoing_query_text(self):
        query_text = "canaryword"
        with tempfile.TemporaryDirectory() as tmp:
            corpus = Path(tmp) / "corpus.db"
            questions = Path(tmp) / "queries.json"
            output = Path(tmp) / "scores.json"
            with sqlite3.connect(corpus) as db:
                db.execute("CREATE TABLE chunks(id INTEGER PRIMARY KEY, content_hash TEXT)")
                db.execute("CREATE VIRTUAL TABLE chunks_fts USING fts5(text)")
                db.execute("INSERT INTO chunks VALUES(997, 'fixture')")
                db.execute("INSERT INTO chunks_fts(rowid, text) VALUES(997, ?)", (query_text,))
            questions.write_text(json.dumps({"queries": [
                {"id": "q1", "category": "test", "query": query_text, "chunk_ids": [997]}
            ]}))
            argv = ["eval3.py", "--mode", "fts", "--corpus", str(corpus),
                    "--queries", str(questions), "--out", str(output)]
            stdout, stderr = io.StringIO(), io.StringIO()
            with (
                patch.object(eval3, "EXPECTED_CHUNKS", 1),
                patch.object(eval3, "EXPECTED_SHA", hashlib.sha256(b"fixture").hexdigest()),
                patch.object(sys, "argv", argv),
                contextlib.redirect_stdout(stdout),
                contextlib.redirect_stderr(stderr),
            ):
                eval3.main()
            self.assertNotIn(query_text, stdout.getvalue() + stderr.getvalue())
            self.assertIn("[eval3] query 1/1 rank=1", stdout.getvalue())
            report = json.loads(output.read_text())
            self.assertEqual(report["per_question"], [{"id": "q1", "category": "test", "rank": 1}])
            self.assertEqual(report["summary"]["recall@10"], 1)


if __name__ == "__main__":
    unittest.main()
