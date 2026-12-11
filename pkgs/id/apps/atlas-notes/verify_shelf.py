#!/usr/bin/env python3
"""Verify persistent collection membership and tag-merge invariants.

Command line: no arguments.
Oracle: exact shelf state after reload equals the requested state; deleting a
collection removes only its memberships, and merging tags preserves the union.
"""

import tempfile
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from shelf import Shelf


def main():
    if len(sys.argv) != 1:
        raise SystemExit("usage: verify_shelf.py")
    with tempfile.TemporaryDirectory(prefix="atlas-notes-shelf-") as directory:
        path = Path(directory) / "shelf.json"
        shelf = Shelf(path)
        shelf.create_collection("reading", "Reading")
        shelf.create_collection("research", "Research")
        shelf.save_citation("citation:alpha", {"source_id": "src-a", "revision_id": "rev-2"})
        shelf.add_to_collection("citation:alpha", "reading")
        shelf.add_to_collection("citation:alpha", "research")
        shelf.add_tag("citation:alpha", "field-notes")
        shelf.add_tag("citation:alpha", "fieldwork")
        shelf.merge_tags("fieldwork", "field-notes")

        # A new instance models an app restart using the same shelf file.
        after_restart = Shelf(path)
        assert after_restart.collections_for("citation:alpha") == ["reading", "research"]
        assert after_restart.tags_for("citation:alpha") == ["field-notes"]
        after_restart.remove_collection("reading")
        restarted_again = Shelf(path)
        assert restarted_again.collections_for("citation:alpha") == ["research"]
        assert restarted_again.citation("citation:alpha") == {
            "source_id": "src-a", "revision_id": "rev-2"
        }
    print("atlas shelf oracle: passed")


if __name__ == "__main__":
    main()
