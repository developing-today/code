#!/usr/bin/env python3
"""Usage: verify_occurrences.py ID_BINARY ATLAS_BINARY TEMP_APP_DIR."""

import contextlib
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

from provider import SessionAtlas
from serve import APP, Notebook


TEXT = "Orchard café — 東京"


def verify(binary, atlas, staging):
    notebook = Notebook(binary, None)
    first, second, _, private = notebook.book["documents"]
    for doc in (first, second, private):
        doc["text"] = TEXT
    # Publish B before A. The two-account authority grants only A.
    notebook.book["documents"] = [second, first, private]
    shutil.copytree(APP, staging, ignore=shutil.ignore_patterns("__pycache__"))
    (staging / "notebook.json").write_text(json.dumps(notebook.book))

    def search():
        result = notebook.search("orchard")
        assert result["response"]["status"]["kind"] == "ready", result
        return result

    with tempfile.TemporaryDirectory() as tmp, contextlib.ExitStack() as stack:
        directory = Path(tmp)
        provider = SessionAtlas(atlas, directory)
        stack.callback(provider.close)
        # Also test the scope where the first *ranked* publication is hidden.
        for allowed in ([first, second], [second], [first]):
            notebook.fixture_reader["allowed_revisions"] = [d["source"] for d in allowed]
            notebook.session_atlas = None
            reference = search()["response"]
            expected = [d["provenance_id"] for d in allowed]
            assert [h["provenance_id"] for h in reference["hits"]] == expected
            assert [len(h["permitted_links"]) for h in reference["hits"]] == (
                [1, 0] if len(allowed) == 2 else [0]
            )
            notebook.session_atlas = provider
            result = search()
            assert result["response"] == reference
            for i, doc in enumerate(allowed):
                assert notebook.open(result["token"], i) == {
                    "source": doc["source"], "text": TEXT, "provenance_id": expected[i],
                }
            database, = directory.rglob("notebook.db")
            with contextlib.closing(sqlite3.connect(database)) as db:
                sessions = [s for s, in db.execute("SELECT id FROM sessions ORDER BY id")]
                assert sessions == expected
                for table in ("chunks", "chunks_fts"):
                    assert db.execute("SELECT count(*) FROM " + table).fetchone() == (1,)
            print(f"PASS reader projection: one indexed chunk, visible publications {expected}")

        # A higher-ranked, late-sorting source must survive the final limit.
        copies = [
            {
                "source": {"source_id": f"copy-{i:02}", "revision_id": "v1"},
                "provenance_id": f"p-{i:02}", "links": [], "current": True,
                "text": "orchard " + ("fruit " * 40) if i < 11 else "orchard",
            }
            for i in range(12)
        ]
        notebook.book["documents"] = list(reversed(copies))
        notebook.fixture_reader["allowed_revisions"] = [d["source"] for d in copies]
        hits = search()["response"]["hits"]
        assert [h["provenance_id"] for h in hits] == ["p-11"] + [
            f"p-{i:02}" for i in range(9)
        ], hits
        print("PASS ranked expansion before ten-hit cutoff")


if __name__ == "__main__":
    verify(*map(Path, sys.argv[1:]))
