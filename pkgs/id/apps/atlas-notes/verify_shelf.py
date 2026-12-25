#!/usr/bin/env python3
"""Verify persistent collection membership and tag-merge invariants.

Command line: no arguments.
Oracle: exact shelf state after reload equals the requested state; deleting a
collection removes only its memberships, and merging tags preserves the union.
"""

from concurrent.futures import ThreadPoolExecutor
import json
import multiprocessing
import tempfile
from unittest.mock import patch
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from shelf import Shelf


def verify_tag_merge(path):
    shelf = Shelf(path)
    for citation in ("shared", "source-only", "target-only"):
        shelf.save_citation(citation, {"source_id": citation, "revision_id": "rev-1"})
    shelf.add_tag("shared", "old")
    shelf.add_tag("shared", "new")
    shelf.add_tag("source-only", "old")
    shelf.add_tag("target-only", "new")

    before = path.read_bytes()
    with patch("shelf.os.replace", side_effect=OSError("simulated tag merge failure")):
        try:
            shelf.merge_tags("old", "new")
        except OSError:
            pass
        else:
            raise AssertionError("unsuccessful tag merge accepted")
    assert path.read_bytes() == before
    reopened = Shelf(path)
    assert reopened.tags_for("source-only") == ["old"]
    assert reopened.tags_for("target-only") == ["new"]
    assert not list(path.parent.glob(".shelf-*"))

    shelf.merge_tags("old", "new")
    reopened = Shelf(path)
    for citation in ("shared", "source-only", "target-only"):
        assert reopened.tags_for(citation) == ["new"]
    # tags_for alone would not catch a persisted duplicate membership.
    assert json.loads(path.read_bytes())["tags"] == {
        "new": ["shared", "source-only", "target-only"],
    }
    print("atlas shelf: atomic tag union and reopen passed")


def edit_shelf_in_child(path, collection, tag, barrier):
    shelf = Shelf(path)
    barrier.wait(timeout=15)
    shelf.add_to_collection("fixture", collection)
    barrier.wait(timeout=15)
    shelf.add_tag("fixture", tag)


def verify_concurrent_processes(path):
    shelf = Shelf(path)
    for name in ("first", "second"):
        shelf.create_collection(name, name)
    shelf.save_citation("fixture", {"source_id": "synthetic", "revision_id": "r1"})

    context = multiprocessing.get_context("spawn")
    barrier = context.Barrier(2)
    children = [
        context.Process(target=edit_shelf_in_child, args=(path, name, f"tag-{name}", barrier))
        for name in ("first", "second")
    ]
    started = []
    try:
        for child in children:
            child.start()
            started.append(child)
        for child in children:
            child.join(timeout=20)
            assert child.exitcode == 0, f"shelf writer exit code: {child.exitcode}"
    finally:
        for child in started:
            if child.is_alive():
                child.terminate()
                child.join(timeout=5)
            child.close()

    reopened = Shelf(path)
    assert reopened.collections_for("fixture") == ["first", "second"]
    assert reopened.tags_for("fixture") == ["tag-first", "tag-second"]
    assert reopened.citation("fixture") == {"source_id": "synthetic", "revision_id": "r1"}
    print("atlas shelf: independent process writes survived reopen")


def main():
    if len(sys.argv) != 1:
        raise SystemExit("usage: verify_shelf.py")
    with tempfile.TemporaryDirectory(prefix="atlas-notes-shelf-") as directory:
        verify_tag_merge(Path(directory) / "tag-merge.json")
        verify_concurrent_processes(Path(directory) / "concurrent-processes.json")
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
        shelf.save_citation("citation:other", {"source_id": "src-b", "revision_id": "rev-1"})
        shelf.add_to_collection("citation:other", "reading")
        assert after_restart.remove_from_collection("citation:alpha", "reading") is True
        another_handle = Shelf(path)
        assert another_handle.remove_from_collection("citation:alpha", "reading") is False
        assert another_handle.collections_for("citation:other") == ["reading"]
        assert another_handle.collections_for("citation:alpha") == ["research"]
        assert another_handle.tags_for("citation:alpha") == ["field-notes"]
        before_bad_detach = path.read_bytes()
        for citation_id, collection_id in [("missing", "reading"), ("citation:alpha", "missing")]:
            try:
                another_handle.remove_from_collection(citation_id, collection_id)
            except ValueError:
                pass
            else:
                raise AssertionError("unknown citation or collection accepted")
            assert path.read_bytes() == before_bad_detach
        print("atlas shelf: single-membership detach and retry passed")
        after_restart.create_collection("archive", "Archive")
        committed = path.read_bytes()
        for target, failure in [("missing", ValueError), ("archive", OSError)]:
            with patch("shelf.os.replace", side_effect=OSError("simulated move failure")):
                try:
                    after_restart.move_between_collections("citation:alpha", "research", target)
                except failure:
                    pass
                else:
                    raise AssertionError("unsuccessful move accepted")
            assert path.read_bytes() == committed
            assert Shelf(path).collections_for("citation:alpha") == ["research"]

        assert after_restart.move_between_collections("citation:alpha", "research", "archive")
        reopened = Shelf(path)
        assert not reopened.move_between_collections("citation:alpha", "research", "archive")
        assert not reopened.move_between_collections("citation:alpha", "archive", "archive")
        assert reopened.collections_for("citation:alpha") == ["archive"]
        assert reopened.move_between_collections("citation:alpha", "archive", "research")
        assert Shelf(path).collections_for("citation:alpha") == ["research"]
        assert Shelf(path).collections_for("citation:other") == ["reading"]
        assert Shelf(path).tags_for("citation:alpha") == ["field-notes"]
        print("atlas shelf: atomic collection move, retry and reversal passed")
        collection_bytes = path.read_bytes()
        browse = [sys.executable, str(Path(__file__).with_name("shelf.py")), str(path), "--collections"]
        first_collections = subprocess.check_output([*browse, "--limit", "2"], text=True)
        assert json.loads(first_collections) == {
            "collections": [{"id": "archive", "name": "Archive"}, {"id": "reading", "name": "Reading"}],
            "next_after": "reading",
        }
        remaining = subprocess.check_output([*browse, "--after", "reading"], text=True)
        assert json.loads(remaining) == {
            "collections": [{"id": "research", "name": "Research"}], "next_after": None,
        }
        refused = subprocess.run([*browse, "--tag", "field-notes"], capture_output=True, check=False)
        assert refused.returncode == 2 and not refused.stdout
        assert path.read_bytes() == collection_bytes
        print("atlas shelf: local collection list pagination and CLI passed")
        after_restart.remove_collection("reading")
        restarted_again = Shelf(path)
        assert restarted_again.collections_for("citation:alpha") == ["research"]
        assert restarted_again.citation("citation:alpha") == {
            "source_id": "src-a", "revision_id": "rev-2"
        }
        # Existing and concurrent handles must merge distinct updates. A cached
        # read/replace cycle here would silently restore superseded memberships.
        writers = [Shelf(path) for _ in range(8)]
        with ThreadPoolExecutor(max_workers=len(writers)) as pool:
            futures = [
                pool.submit(writer.add_tag, "citation:alpha", f"tag:{n}")
                for n, writer in enumerate(writers)
            ]
            for future in futures:
                future.result()
        assert shelf.tags_for("citation:alpha") == ["field-notes", *(f"tag:{n}" for n in range(8))]
        assert shelf.collections_for("citation:alpha") == ["research"]

        # An unsuccessful replace leaves neither uncommitted memory nor a
        # partially written file; a retry on the same handle can still succeed.
        committed = path.read_bytes()
        with patch("shelf.os.replace", side_effect=OSError("simulated write failure")):
            try:
                shelf.add_tag("citation:alpha", "retry")
            except OSError:
                pass
            else:
                raise AssertionError("write failure was swallowed")
        assert path.read_bytes() == committed and "retry" not in shelf.tags_for("citation:alpha")
        assert not list(path.parent.glob(".shelf-*"))
        shelf.add_tag("citation:alpha", "retry")
        assert "retry" in Shelf(path).tags_for("citation:alpha")

        valid = {"source_id": "src-a", "revision_id": "rev-2", "provenance_id": "publication:a2"}
        shelf.save_citation("citation:beta", valid)
        valid["source_id"] = "changed by caller"
        assert shelf.citation("citation:beta")["source_id"] == "src-a"
        shelf.citation("citation:beta")["revision_id"] = "changed by reader"
        assert shelf.citation("citation:beta")["revision_id"] == "rev-2"
        committed = path.read_bytes()
        for bad in [
            {"source_id": "src-a"},
            {"source_id": "src-a", "revision_id": []},
            {"source_id": "src-a", "revision_id": "rev-2", "text": "private source"},
            {"source_id": "src-a", "revision_id": "rev-2", "grant": "private grant"},
            {"source_id": "src-a", "revision_id": "rev-2", "session": "private session"},
        ]:
            try:
                shelf.save_citation("citation:bad", bad)
            except ValueError:
                pass
            else:
                raise AssertionError("invalid reference admitted")
            assert path.read_bytes() == committed
            invalid_state = json.loads(committed)
            invalid_state["citations"]["citation:bad"] = bad
            path.write_text(json.dumps(invalid_state), encoding="utf-8")
            try:
                Shelf(path)
            except ValueError:
                pass
            else:
                raise AssertionError("invalid persisted reference admitted")
            path.write_bytes(committed)
    print("atlas shelf oracle: passed")


if __name__ == "__main__":
    main()
