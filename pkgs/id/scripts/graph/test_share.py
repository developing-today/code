"""End-to-end oracles for minimum disclosure, pinned requests and placement."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, cid, digest
from exchange import publish_selected
from selection import select
from test_exchange import RecordingS3


class ShareTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.sender = Collection(self.root / "sender")
        self.reader = Collection(self.root / "reader", inline=0)
        self.addCleanup(self.sender.close)
        self.addCleanup(self.reader.close)
        self.file = self.root / "data"
        self.file.write_bytes(b"hello")
        self.a = self.sender.add(self.file, "first", ["alpha"])
        self.alias = self.sender.add(self.file, "private alias", ["private locator"])
        self.file.write_bytes(b"world")
        self.b = self.sender.add(self.file, "second", ["beta"])
        self.c = self.sender.add(self.file, "third", ["gamma"])
        self.e = self.sender.link(self.a, "cites", self.b, "evidence")
        self.f = self.sender.link(self.b, "on", self.c)
        self.p = self.sender.annotate(self.e, "topic", "canopy")
        self.q = self.sender.annotate(self.p, "reviewed", True)
        self.secret = self.sender.annotate(self.e, "private", "canopy")
        self.sender.link(self.alias, "on", self.c)
        self.query = "MATCH (a)-[e:cites]->(b)-[f:on]->(c) RETURN e,f.id"
        self.refs = self.root / "refs"
        self.delta = self.root / "delta"
        self.request = self.root / "wanted"
        self.location = self.root / "bucket"

    def cli(self, *args, device="sender", ok=True):
        cmd = [sys.executable, str(Path(__file__).with_name("graph.py")), "--store",
               str(self.root / device), "--inline", "0" if device == "reader" else "4096"]
        r = subprocess.run([*cmd, *map(str, args)], text=True, capture_output=True, timeout=15)
        if ok:
            self.assertEqual(r.returncode, 0, r.stderr)
            return json.loads(r.stdout)
        self.assertNotEqual(r.returncode, 0, args)
        self.assertNotIn("Traceback", r.stderr)
        self.assertEqual(r.stdout, "")

    def test_ranked_trail_and_projection(self):
        # Oracle: one semantic-only hit on the citation. Its selected assertion
        # travels, but ranks, embeddings, unreturned links and other keys do not.
        vectors = self.root / "vectors"

        def sha(text):
            return hashlib.sha256(text.encode()).hexdigest()

        vectors.write_text(json.dumps({"model": "fixture@1", "query_sha256": sha("trees"),
                                       "query": [1, 0], "documents": {
                                           sha('topic "canopy"'): [1, 0]}}))
        args = ["--search", "trees", "--vectors", vectors, "--seed", "e",
                "--via-property", "topic"]
        report = self.cli("share", "--match", self.query, *args)
        ids = {self.a, self.b, self.c, self.e, self.f, self.p}
        self.assertEqual(set(report["objects"]), ids)
        self.assertEqual(report["source_bytes"], 10)
        self.assertEqual(report["unique_hashes"], 2)
        self.assertEqual(report["included_bytes"], 0)
        one = self.cli("share", "--match", self.query.replace("e,f.id", "c"), *args)
        self.assertEqual(set(one["objects"]), {self.c})
        self.cli("share", "--match", self.query, *args, "--pack", self.refs,
                 "--expect-pin", report["pin"])
        self.assertEqual(cid(self.refs.read_bytes()), report["pin"])
        self.reader.unpack(self.refs)
        self.assertEqual(self.reader.objects(), report["objects"])
        self.assertEqual(self.reader.missing(), sorted([cid(b"hello"), cid(b"world")]))
        # No search fallback, even on a graph with a matching trail.
        self.cli("share", "--match", self.query, "--search", "absent",
                 "--publish", self.location, ok=False)
        self.assertFalse(self.location.exists())

    def test_scoped_resume_and_integrity(self):
        # Oracle: reader has 'world' through another ID and an unrelated
        # missing reference. Neither belongs in the request or the response.
        self.reader.add(self.file, "already local")
        self.reader.reference(cid(b"other"), 5, "unrelated", [], "bytes")
        args = ["share", "--root", self.e, "--key", "topic"]
        report = self.cli(*args, "--pack", self.refs)
        self.reader.unpack(self.refs)
        wanted = self.cli("missing", "--pack", self.refs, device="reader")
        self.assertEqual(wanted["pin"], report["pin"])
        self.assertEqual(wanted["hashes"], [cid(b"hello")])
        self.assertEqual(wanted["reply_pin"], self.cli("share", "--root", self.a)["pin"])
        self.request.write_text(json.dumps(wanted))
        send = [*args, "--requested", self.request, "--pack", self.delta, "--full"]
        receipt = self.cli(*send)
        self.assertEqual(receipt["included_bytes"], 5)
        self.assertEqual(receipt["descriptors"], 1)
        self.assertEqual(self.cli("unpack", self.delta, "--requested", self.request,
                                  device="reader"), 1)
        self.assertEqual(self.reader.placement(cid(b"hello")), "bucket")
        self.assertEqual(self.sender.placement(cid(b"hello")), "inline")
        self.assertEqual(self.reader.read(self.reader.objects()[self.a]), b"hello")
        self.assertNotIn(self.alias, self.reader.objects())
        self.assertNotIn(self.secret, self.reader.objects())
        self.assertIn(self.p, self.reader.objects())
        self.assertEqual(self.cli("missing", "--pack", self.refs, device="reader")["hashes"], [])
        (self.reader.bucket / digest(cid(b"hello"))).write_bytes(b"wrong")
        self.assertEqual(self.cli("missing", "--pack", self.refs, device="reader"), wanted)
        self.reader.unpack(self.delta)
        self.assertEqual(self.reader.missing(), [cid(b"other")])
        self.cli("missing", "--pack", self.delta, device="reader", ok=False)

    def test_wrong_pin_and_extra_hashes(self):
        # Oracle: stale selection or a request naming another local hash
        # cannot create an output, even if a valid hash precedes the bad one.
        self.file.write_bytes(b"outside")
        self.sender.add(self.file)
        args = ["share", "--root", self.a, "--aliases"]
        pin = self.cli(*args)["pin"]
        for hashes in [[cid(b"hello"), cid(b"outside")], [cid(b"hello")] * 2, None]:
            self.request.write_text(json.dumps({"pin": pin, "hashes": hashes,
                                                "reply_pin": pin}))
            self.cli(*args, "--requested", self.request, "--pack", self.delta, "--full", ok=False)
            self.assertFalse(self.delta.exists())
        self.request.write_text(json.dumps({"pin": pin, "hashes": [cid(b"hello")],
                                            "reply_pin": pin}))
        self.sender.reference(cid(b"hello"), 5, "later", [], "bytes")
        self.cli(*args, "--requested", self.request, "--pack", self.delta, "--full", ok=False)
        self.cli(*args, "--expect-pin", pin, "--publish", self.location, ok=False)
        self.assertFalse(self.location.exists())
        self.assertFalse(self.delta.exists())

    def test_receiver_checks_before_import(self):
        # Oracle: no descriptors or content published for a substituted
        # response, even when it holds exactly the requested source bytes.
        pin = self.cli("share", "--root", self.a, "--pack", self.refs)["pin"]
        wanted = self.cli("missing", "--pack", self.refs, device="reader")
        self.request.write_text(json.dumps(wanted))
        self.cli("share", "--root", self.a, "--aliases", "--pack", self.delta, "--full")
        self.cli("unpack", self.delta, "--requested", self.request, device="reader", ok=False)
        self.cli("unpack", self.delta, "--expect-pin", pin, device="reader", ok=False)
        self.cli("unpack", self.refs, "--requested", self.request, device="reader", ok=False)
        self.assertEqual(self.reader.objects(), {})
        self.assertEqual(self.reader.placement(cid(b"hello")), "missing")
        self.assertEqual(self.cli("unpack", self.refs, "--expect-pin", pin, device="reader"), 1)
        self.cli("share", "--root", self.a, "--pack", self.root / "full", "--full")
        self.cli("unpack", self.root / "full", "--expect-pin", pin, device="reader")
        self.assertEqual(self.reader.missing(), [])

    def test_link_to_link_and_bucket(self):
        # Oracle: explicitly selected evidence carries two links as endpoints.
        # Compare reference, full, published and re-imported inventories.
        proof = self.sender.link(self.e, "supports", self.f)
        args = ["share", "--root", proof, "--aliases", "--properties"]
        report = self.cli(*args)
        expected = {self.a, self.b, self.c, self.alias, self.e, self.f, self.p,
                    self.q, self.secret, proof}
        self.assertEqual(set(report["objects"]), expected)
        pin = report["pin"]
        pack = self.cli(*args, "--pack", self.refs, "--full")
        self.assertEqual(pack["included_bytes"], 10)
        self.assertEqual(self.cli(*args, "--publish", self.location, "--full")["pin"], pin)
        self.assertEqual(len(list(self.location.glob("blob-*"))), 2)
        self.cli("pull", self.location, pin, "--full", device="reader")
        self.assertEqual(self.reader.objects(), report["objects"])
        self.reader.pack(self.delta, full=True)
        self.assertEqual(self.refs.read_bytes(), self.delta.read_bytes())

    def test_recording_s3(self):
        # Oracle: only the two selected payloads, then one manifest, are uploaded.
        import exchange
        bucket = RecordingS3()
        with patch.object(exchange._S3, "__init__", return_value=None):
            remote = exchange._S3("example", "", None)
        remote.client, remote.bucket, remote.prefix, remote.errors = bucket, "example", "", ()
        objects = select(self.sender, [self.e])
        with patch.object(self.sender, "objects", side_effect=AssertionError("full export")):
            pin = publish_selected(self.sender, remote, objects, True)
        names = [f"blob-{digest(pin)}-{digest(h)}" for h in sorted([cid(b"hello"), cid(b"world")])]
        self.assertEqual(bucket.requests, [("put", "example", name)
                                           for name in names + ["pack-" + digest(pin)]])
        self.assertNotIn(b"private", bucket.objects["pack-" + digest(pin)])

    def test_invalid_options_before_open(self):
        # Oracle: invalid combinations and scalar projections cannot create a store.
        root = ["--root", self.e]
        for args in [[], ["--root", "bad"], [*root, "--match", self.query],
                     [*root, "--search", "x"], [*root, "--key", " padded"],
                     [*root, "--key", "x", "--properties"], [*root, "--full"],
                     [*root, "--requested", "wanted", "--pack", "x"],
                     [*root, "--endpoint", "https://example.org"],
                     ["--match", self.query.replace("e,f.id", "e.note")]]:
            self.cli("share", *args, device="bad", ok=False)
            self.assertFalse((self.root / "bad").exists())
