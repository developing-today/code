"""Verify ranked citation handoff through the real local graph CLI.

The pack proves which descriptors were selected, not the search ranking,
the author's identity, or a recipient's permission to read the content.
"""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1] / "scripts" / "graph"
sys.path.insert(0, str(SCRIPTS))
from collection import Collection, cid


class RankedCitationContract(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.sender = self.root / "sender"
        self.receiver = self.root / "receiver"
        with_source = Collection(self.sender)
        try:
            def descriptor(label):
                data = label.encode()
                return with_source.reference(cid(data), len(data), label, [], "text")

            self.origin = descriptor("Orchard note")
            self.first = descriptor("Eastern observation")
            self.second = descriptor("Western observation")
            self.east = with_source.link(self.origin, "cites", self.first)
            self.west = with_source.link(self.origin, "cites", self.second)
            self.east_topic = with_source.annotate(self.east, "topic", "east")
            self.west_topic = with_source.annotate(self.west, "topic", "west")
        finally:
            with_source.close()
        self.vectors = self.root / "vectors.json"
        self.pack = self.root / "citation.idpack"
        self.query = "MATCH (a)-[e:cites]->(b) RETURN e LIMIT 1"
        self.select = ("share", "--match", self.query, "--search", "migration",
                       "--vectors", self.vectors, "--seed", "e", "--via-property", "topic")

    def ranking(self, query, *topics):
        # The existing CLI consumes precomputed fixture vectors, not a provider.
        def digest(value):
            return hashlib.sha256(value.encode()).hexdigest()

        docs = {
            digest(f'topic "{topic}"'): [int(index == 0), int(index != 0)]
            for index, topic in enumerate(topics)
        }
        self.vectors.write_text(json.dumps({
            "model": "citation-fixture@1", "query_sha256": digest(query),
            "query": [1, 0], "documents": docs,
        }), encoding="utf-8")

    def cli(self, *args, receiver=False, failure=None):
        store = self.receiver if receiver else self.sender
        result = subprocess.run(
            [sys.executable, str(SCRIPTS / "graph.py"), "--store", str(store),
             *map(str, args)], capture_output=True, text=True, timeout=15,
        )
        if failure is not None:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(failure, result.stderr)
            self.assertEqual(result.stdout, "")
            return
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_ranked_and_explicit_citations_match_in_a_clean_receiver(self):
        self.ranking("migration", "east", "west")
        ranked = self.cli(*self.select)
        direct = self.cli("share", "--root", self.east, "--root", self.east_topic)
        self.assertEqual(ranked, direct)
        self.assertEqual(set(ranked["objects"]),
                         {self.origin, self.first, self.east, self.east_topic})
        self.assertEqual(ranked["included_bytes"], 0)
        self.cli(*self.select, "--expect-pin", ranked["pin"], "--pack", self.pack)
        explicit = self.root / "explicit.idpack"
        self.cli("share", "--root", self.east, "--root", self.east_topic, "--pack", explicit)
        self.assertEqual(self.pack.read_bytes(), explicit.read_bytes())
        self.cli("unpack", self.pack, "--expect-pin", direct["pin"], receiver=True)
        recipient = Collection(self.receiver)
        try:
            self.assertEqual(recipient.objects(), direct["objects"])
            self.assertEqual(set(recipient.missing()),
                             {cid(b"Orchard note"), cid(b"Eastern observation")})
        finally:
            recipient.close()

    def test_offline_recipient_recomputes_relation_and_pack(self):
        self.ranking("migration", "east", "west")
        selected = self.cli(*self.select)
        self.cli(*self.select, "--expect-pin", selected["pin"], "--pack", self.pack)
        self.cli("unpack", self.pack, "--expect-pin", selected["pin"], receiver=True)
        received = self.pack.read_bytes()
        self.pack.unlink()
        self.vectors.unlink()
        shutil.rmtree(self.sender)
        self.assertFalse(self.sender.exists())

        relation = self.cli("share", "--match", self.query, receiver=True)
        self.assertEqual(set(relation["objects"]), {self.origin, self.first, self.east})
        edge = relation["objects"][self.east]
        self.assertEqual((edge["from"], edge["relation"], edge["to"]),
                         (self.origin, "cites", self.first))
        self.assertNotIn(self.west, relation["objects"])

        reproduced = self.root / "recipient.idpack"
        replay = self.cli("share", "--root", self.east, "--root", self.east_topic,
                          "--expect-pin", selected["pin"], "--pack", reproduced, receiver=True)
        preview = self.cli("share", "--root", self.east, "--root", self.east_topic, receiver=True)
        self.assertEqual(preview, selected)
        self.assertEqual(replay["pin"], selected["pin"])
        self.assertEqual(reproduced.read_bytes(), received)
        self.assertFalse(self.sender.exists())

    def test_score_changes_keep_reference_pin_when_selected_citation_is_unchanged(self):
        self.ranking("migration", "east", "west")
        first = self.cli(*self.select)
        self.cli(*self.select, "--expect-pin", first["pin"], "--pack", self.pack)
        self.assertEqual(set(first["objects"]),
                         {self.origin, self.first, self.east, self.east_topic})

        # Both cosine scores move, but east stays above west. The selected
        # graph descriptors, not the embedding values, define the reference pin.
        changed = json.loads(self.vectors.read_text(encoding="utf-8"))
        changed["documents"][hashlib.sha256(b'topic "east"').hexdigest()] = [3, 1]
        changed["documents"][hashlib.sha256(b'topic "west"').hexdigest()] = [1, 3]
        self.vectors.write_text(json.dumps(changed), encoding="utf-8")
        self.assertEqual(self.cli(*self.select), first)

        later_pack = self.root / "same-selection.idpack"
        self.cli(*self.select, "--expect-pin", first["pin"], "--pack", later_pack)
        self.assertEqual(later_pack.read_bytes(), self.pack.read_bytes())

    def test_changed_top_hit_refuses_export_with_old_pin(self):
        self.ranking("migration", "east", "west")
        before = self.cli(*self.select)
        self.ranking("migration", "west", "east")
        after = self.cli(*self.select)
        self.assertEqual(set(after["objects"]),
                         {self.origin, self.second, self.west, self.west_topic})
        self.assertNotEqual(after["pin"], before["pin"])
        self.cli(*self.select, "--expect-pin", before["pin"], "--pack", self.pack,
                 failure="selection changed since preview")
        self.assertFalse(self.pack.exists())

    def test_offline_recipient_keeps_existing_citation_on_pin_mismatch(self):
        self.ranking("migration", "east", "west")
        earlier = self.cli(*self.select, "--pack", self.pack)
        self.cli("unpack", self.pack, "--expect-pin", earlier["pin"], receiver=True)

        later_pack = self.root / "later.idpack"
        self.ranking("migration", "west", "east")
        later = self.cli(*self.select, "--pack", later_pack)
        self.assertNotEqual(later["pin"], earlier["pin"])
        self.vectors.unlink()
        shutil.rmtree(self.sender)

        self.cli("unpack", later_pack, "--expect-pin", earlier["pin"], receiver=True,
                 failure="pack does not match the expected reference pin")
        recipient = Collection(self.receiver)
        try:
            self.assertEqual(set(recipient.objects()),
                             {self.origin, self.first, self.east, self.east_topic})
            self.assertEqual(set(recipient.missing()),
                             {cid(b"Orchard note"), cid(b"Eastern observation")})
        finally:
            recipient.close()

        for _ in range(2):
            self.cli("unpack", later_pack, "--expect-pin", later["pin"], receiver=True)
        recipient = Collection(self.receiver)
        try:
            self.assertEqual(set(recipient.objects()),
                             {self.origin, self.first, self.east, self.east_topic,
                              self.second, self.west, self.west_topic})
            self.assertEqual(set(recipient.missing()),
                             {cid(b"Orchard note"), cid(b"Eastern observation"),
                              cid(b"Western observation")})
            self.assertFalse(self.sender.exists())
        finally:
            recipient.close()

    def test_empty_ranked_result_never_exports_a_fallback(self):
        self.cli("share", "--match", self.query, "--search", "no-such-citation",
                 "--seed", "e", "--via-property", "topic", "--pack", self.pack,
                 failure="no paths matched")
        self.assertFalse(self.pack.exists())


if __name__ == "__main__":
    unittest.main()
