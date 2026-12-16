"""Graph exchange oracles over a temporary directory and a recording S3 client."""
import io
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from collection import CHUNK, Collection, cid, digest
from exchange import open_bucket, publish, pull


class RecordingS3:
    def __init__(self):
        self.objects = {}
        self.requests = []

    def put_object(self, *, Bucket, Key, Body):
        self.requests.append(("put", Bucket, Key))
        self.objects[Key] = Body.read()

    def get_object(self, *, Bucket, Key):
        self.requests.append(("get", Bucket, Key))
        return {"Body": io.BytesIO(self.objects[Key])}


class ExchangeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.sender = self.store("sender", 1 << 20)
        self.reader = self.store("reader", 0)
        self.location = self.root / "shared"
        self.bucket = open_bucket(self.location)
        self.file = self.root / "source"
        self.data = b"payload" * CHUNK
        self.file.write_bytes(self.data)
        self.key = cid(self.data)
        a = self.sender.add(self.file, "original", ["peer:one"])
        b = self.sender.add(self.file, "copy", ["peer:two"])
        self.sender.link(b, "copy-of", a, "alternate source")

    def store(self, name, inline):
        collection = Collection(self.root / name, inline)
        self.addCleanup(collection.close)
        return collection

    def test_reference_pack_oracle_and_independent_cache_placement(self):
        pin = publish(self.sender, self.bucket)
        path = self.root / "refs.pack"
        self.sender.pack(path)
        self.assertEqual(pin, cid(path.read_bytes()))
        self.assertEqual(list(self.location.iterdir()), [self.location / ("pack-" + digest(pin))])
        self.assertEqual(pull(self.reader, self.bucket, pin), 3)
        self.assertEqual(self.reader.objects(), self.sender.objects())
        self.assertEqual(self.reader.missing(), [self.key])
        self.assertEqual(publish(self.sender, self.bucket, full=True), pin)
        self.assertEqual(len(list(self.location.glob("blob-*"))), 1)
        pull(self.reader, self.bucket, pin, full=True)
        self.assertEqual(self.sender.placement(self.key), "inline")
        self.assertEqual(self.reader.placement(self.key), "bucket")
        local = self.reader.bucket / digest(self.key)
        local.write_bytes(b"corrupt")
        pull(self.reader, self.bucket, pin, full=True)
        self.assertEqual(local.read_bytes(), self.data)

    def test_non_bool_full_is_refused_before_any_transfer(self):
        # Oracle: full="false" must not upload or fetch payload blobs.
        with self.assertRaises(ValueError):
            publish(self.sender, self.bucket, full="false")
        self.assertEqual(list(self.location.iterdir()), [])
        pin = publish(self.sender, self.bucket)
        with self.assertRaises(ValueError):
            pull(self.reader, self.bucket, pin, full="false")
        self.assertEqual(self.reader.objects(), {})

    def test_malformed_collection_or_bucket_refused_before_transfer(self):
        # Oracle: ValueError before any bucket read/write, never
        # AttributeError after manifest assembly or fetch.
        pin = publish(self.sender, self.bucket)
        before = sorted(p.name for p in self.location.iterdir())
        for bad_collection in [None, "store", 123, object()]:
            with self.assertRaises(ValueError):
                publish(bad_collection, self.bucket)
            with self.assertRaises(ValueError):
                publish(bad_collection, self.bucket, full=True)
            with self.assertRaises(ValueError):
                pull(bad_collection, self.bucket, pin)
            with self.assertRaises(ValueError):
                pull(bad_collection, self.bucket, pin, full=True)
        for bad_bucket in [None, "bucket", 123, object()]:
            with self.assertRaises(ValueError):
                publish(self.sender, bad_bucket)
            with self.assertRaises(ValueError):
                pull(self.reader, bad_bucket, pin)
        self.assertEqual(sorted(p.name for p in self.location.iterdir()), before)
        self.assertEqual(self.reader.objects(), {})

    def test_other_pins_do_not_supply_reference_only_payloads(self):
        publish(self.sender, self.bucket, full=True)
        refs = self.store("refs", 0)
        refs.reference(self.key, len(self.data), "other", [], "bytes")
        pin = publish(refs, self.bucket)
        with self.assertRaises(FileNotFoundError):
            pull(self.reader, self.bucket, pin, full=True)
        self.assertEqual(self.reader.objects(), {})

    def test_atomic_rejection_of_bad_last_payload_or_manifest(self):
        self.file.write_bytes(b"second")
        self.sender.add(self.file)
        pin = publish(self.sender, self.bucket, full=True)
        last = sorted(self.location.glob("blob-*"))[-1]
        original = last.read_bytes()
        for bad in [original[:-1], original + b"!", b"!" * len(original)]:
            last.write_bytes(bad)
            with self.assertRaises(ValueError):
                pull(self.reader, self.bucket, pin, full=True)
            self.assertEqual(self.reader.objects(), {})
            self.assertEqual(list(self.reader.bucket.iterdir()), [])
        pack = self.location / ("pack-" + digest(pin))
        pack.write_bytes(pack.read_bytes().replace(b"original", b"modified"))
        with self.assertRaisesRegex(ValueError, "manifest digest"):
            pull(self.reader, self.bucket, pin)
        pack.unlink()
        pack.symlink_to(self.file)
        with self.assertRaises(OSError):
            pull(self.reader, self.bucket, pin)

    def test_s3_exact_operations_and_verified_cache_hit(self):
        client = RecordingS3()
        endpoint = "https://example.invalid"
        def make_client(service, endpoint_url):
            self.assertEqual((service, endpoint_url), ("s3", endpoint))
            return client

        errors = SimpleNamespace(BotoCoreError=RuntimeError, ClientError=OSError)
        modules = {"boto3": SimpleNamespace(client=make_client),
                   "botocore": SimpleNamespace(exceptions=errors), "botocore.exceptions": errors}
        with patch.dict("sys.modules", modules):
            bucket = open_bucket("s3://example/graphs/team/", endpoint)
        pin = publish(self.sender, bucket, full=True)
        pull(self.reader, bucket, pin, full=True)
        pull(self.reader, bucket, pin, full=True)
        pack = "graphs/team/pack-" + digest(pin)
        blob = f"graphs/team/blob-{digest(pin)}-{digest(self.key)}"
        self.assertEqual(client.requests, [
            ("put", "example", blob), ("put", "example", pack),
            ("get", "example", pack), ("get", "example", blob), ("get", "example", pack)
        ])
        self.assertEqual(self.reader.missing(), [])

    def test_published_cli_pin_roundtrip(self):
        # Oracle: same pin for references and full, byte-identical restored pack.
        def invoke(device, *args):
            return subprocess.check_output([
                sys.executable, str(Path(__file__).with_name("graph.py")),
                "--store", self.root / device, *args,
            ]).decode().strip()

        pin = invoke("sender", "publish", self.location)
        self.assertEqual(invoke("receiver", "pull", self.location, pin), "3")
        self.assertIn(self.key, invoke("receiver", "missing"))
        self.assertEqual(invoke("sender", "publish", self.location, "--full"), pin)
        invoke("receiver", "pull", self.location, pin, "--full")
        self.assertEqual(invoke("receiver", "missing"), "[]")
        for device in ("sender", "receiver"):
            invoke(device, "pack", self.root / (device + ".idpack"), "--full")
        self.assertEqual((self.root / "sender.idpack").read_bytes(),
                         (self.root / "receiver.idpack").read_bytes())

    def test_paths_are_never_supplied_by_a_pin(self):
        for bad in ["../file", "content/raw-blake3-256." + "../" * 20]:
            with self.assertRaises(ValueError):
                pull(self.reader, self.bucket, bad)
        for uri in ["s3://example/../other", "s3://example/path?query", "ftp://invalid"]:
            with self.assertRaises(ValueError):
                open_bucket(uri)
        with self.assertRaises(ValueError):
            open_bucket("s3://example", "http://example.invalid")

    def test_open_bucket_rejects_non_string_location_and_endpoint(self):
        # Fail-closed ValueError contract: no TypeError/AttributeError leaks
        # from os.fspath/urlsplit on caller-supplied non-strings.
        for bad in [123, None, b"/tmp/bucket", 1.5, ["s3://example"]]:
            with self.assertRaises(ValueError):
                open_bucket(bad)
        for bad_endpoint in [123, b"https://example.invalid", ["https://example.invalid"]]:
            with self.assertRaises(ValueError):
                open_bucket("s3://example", bad_endpoint)
        # Malformed endpoint ports/whitespace fail in open_bucket itself
        # (#23454), before any S3 client construction.
        for bad_endpoint in ["https://host:bad", "https://host:99999",
                             "https://host:0", " https://host",
                             "https://ho st", "https://host\n"]:
            with self.subTest(endpoint=bad_endpoint), \
                    self.assertRaises(ValueError):
                open_bucket("s3://example", bad_endpoint)
        # Path locations remain legitimate.
        bucket = open_bucket(self.root / "path-bucket")
        self.assertTrue((self.root / "path-bucket").is_dir())
        self.assertIsNotNone(bucket)

    def test_open_bucket_rejects_file_fifo_and_dangling_symlink_locations(self):
        # Filesystem-shape locations fail closed with ValueError, never
        # a raw FileExistsError/NotADirectoryError from mkdir.
        import os
        plain = self.root / "plain-file"
        plain.write_bytes(b"x")
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        dangling = self.root / "dangling"
        dangling.symlink_to(self.root / "missing-target")
        link_to_file = self.root / "link-to-file"
        link_to_file.symlink_to(plain)
        for bad in [plain, fifo, dangling, link_to_file,
                    plain / "child", plain / "a" / "b"]:
            with self.subTest(location=str(bad)), \
                    self.assertRaisesRegex(ValueError, "private bucket"):
                open_bucket(bad)
        # Legitimate locations still open: fresh nested and existing.
        nested = open_bucket(self.root / "fresh" / "nested")
        self.assertTrue((self.root / "fresh" / "nested").is_dir())
        self.assertIsNotNone(nested)
        self.assertIsNotNone(open_bucket(self.location))


    def test_open_bucket_rejects_surrogate_and_overlong_inputs(self):
        # Boundary: no UnicodeEncodeError/OSError leaks from mkdir,
        # and no surrogate/unbounded endpoint reaches the S3 client.
        for bad in ["\ud800bucket", "x" * 4097]:
            with self.assertRaises(ValueError) as caught:
                open_bucket(bad)
            self.assertIs(type(caught.exception), ValueError)
        for bad_endpoint in ["https://\ud800.example",
                             "https://example.com/" + "a" * 2048]:
            with self.assertRaises(ValueError):
                open_bucket("s3://example", bad_endpoint)

if __name__ == "__main__":
    unittest.main()
