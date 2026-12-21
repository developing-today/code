"""Reopen an exported local reference shelf without its source workspace."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

APP = Path(__file__).resolve().parents[1] / "apps" / "atlas-notes"
sys.path.insert(0, str(APP))
from shelf import Shelf


class PortableShelf(unittest.TestCase):
    def test_only_the_reference_shelf_moves_between_processes(self):
        with TemporaryDirectory(prefix="atlas-portable-shelf-") as scratch:
            source = Path(scratch) / "source"
            destination = Path(scratch) / "destination"
            source.mkdir()
            destination.mkdir()
            source_path = source / "shelf.json"
            (source / "passage.txt").write_text("Synthetic passage kept on the originating host.", encoding="utf-8")
            shelf = Shelf(source_path)
            shelf.create_collection("reading", "Reading")
            shelf.create_collection("research", "Research")
            record = {"source_id": "synthetic-source", "revision_id": "r2", "provenance_id": "publication:r2"}
            shelf.save_citation("kept", record)
            shelf.save_citation("untagged", {"source_id": "other", "revision_id": "r1"})
            for name in ("reading", "research"):
                shelf.add_to_collection("kept", name)
            shelf.add_to_collection("untagged", "research")
            shelf.add_tag("kept", "review")

            original = source_path.read_bytes()
            stored = json.loads(original)["citations"]["kept"]
            self.assertEqual(stored, record)
            self.assertNotIn(b"Synthetic passage", original)
            copy_path = destination / "shelf.json"
            shutil.copyfile(source_path, copy_path)
            self.assertEqual(list(destination.iterdir()), [copy_path])

            run = subprocess.run(
                [sys.executable, "-B", "-c", """
import json
from pathlib import Path
import sys
sys.path.insert(0, sys.argv[1])
from shelf import Shelf

shelf = Shelf(Path("shelf.json"))
page = shelf.browse_ids(collection="research", tag="review", limit=1)
print(json.dumps({"page": page, "reference": shelf.citation("kept")}))
shelf.remove_from_collection("kept", "reading")
                """, str(APP)],
                check=True, capture_output=True, text=True, cwd=destination, timeout=15,
            )
            self.assertEqual(json.loads(run.stdout), {
                "page": {"citation_ids": ["kept"], "next_after": None}, "reference": record,
            })
            self.assertEqual(source_path.read_bytes(), original)
            self.assertEqual(shelf.collections_for("kept"), ["reading", "research"])
            self.assertEqual(Shelf(copy_path).collections_for("kept"), ["research"])
            self.assertEqual(Shelf(copy_path).tags_for("kept"), ["review"])


if __name__ == "__main__":
    unittest.main()
