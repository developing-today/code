"""Pinned graph pack exchange. No remote listing, source resolution or policy import."""
from contextlib import contextmanager
import io
import os
from pathlib import Path
import re
import shutil
import stat
import tempfile
from urllib.parse import urlsplit

from collection import (
    CHUNK, MAGIC, MAGIC_V2, MAX_HEADER, MAX_PACK, cid, copy_exact, decode, digest, encode, inventory,
    pack_magic,
)


class _Directory:
    def __init__(self, root):
        self.root = Path(root)
        try:
            self.root.mkdir(mode=0o700, parents=True, exist_ok=True)
        except OSError:
            # Existing file/FIFO/dangling symlink (FileExistsError) and
            # file-parent paths (NotADirectoryError) fail closed with the
            # same ValueError as a symlink-to-directory below, never a
            # raw OSError leak from mkdir.
            raise ValueError("expected a private bucket directory") from None
        if self.root.is_symlink() or not self.root.is_dir():
            raise ValueError("expected a private bucket directory")

    @contextmanager
    def get(self, name):
        # All names come from locally assembled, flat, digest-only keys.
        fd = os.open(self.root / name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as src:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                raise ValueError("bucket object must be a regular file")
            yield src

    def put(self, name, src):
        with tempfile.TemporaryDirectory(dir=self.root) as tmp:
            with tempfile.NamedTemporaryFile(dir=tmp, delete=False) as out:
                shutil.copyfileobj(src, out, CHUNK)
            os.replace(out.name, self.root / name)


class _S3:
    def __init__(self, bucket, prefix, endpoint):
        try:
            import boto3
            from botocore.exceptions import BotoCoreError, ClientError
        except ImportError as error:
            raise RuntimeError("install boto3 for s3:// buckets") from error
        self.errors = (BotoCoreError, ClientError)
        self.bucket, self.prefix = bucket, prefix
        try:
            self.client = boto3.client("s3", endpoint_url=endpoint)
        except self.errors as error:
            raise RuntimeError("could not initialize S3 client") from error

    @contextmanager
    def get(self, name):
        try:
            body = self.client.get_object(Bucket=self.bucket, Key=self.prefix + name)["Body"]
            try:
                yield body
            finally:
                body.close()
        except self.errors as error:
            raise RuntimeError("S3 object read failed") from error

    def put(self, name, src):
        try:
            self.client.put_object(Bucket=self.bucket, Key=self.prefix + name, Body=src)
        except self.errors as error:
            raise RuntimeError("S3 object write failed") from error


def open_bucket(location: str, endpoint: str | None = None):
    """Open a caller-selected private POSIX directory or S3 bucket and prefix."""
    try:
        location = os.fspath(location)
    except TypeError:
        raise ValueError("expected a private directory or s3://bucket/prefix") from None
    if not isinstance(location, str):
        raise ValueError("expected a private directory or s3://bucket/prefix")
    # Boundary: surrogate/overlong locations leaked UnicodeEncodeError
    # or OSError from mkdir, and a surrogate/unbounded endpoint passed
    # validation through to the S3 client.
    try:
        location.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError("expected a private directory or s3://bucket/prefix") from None
    if len(location) > 4096:
        raise ValueError("expected a private directory or s3://bucket/prefix")
    if endpoint is not None and not isinstance(endpoint, str):
        raise ValueError("expected an HTTPS S3 endpoint")
    if endpoint is not None:
        try:
            endpoint.encode("utf-8")
        except UnicodeEncodeError:
            raise ValueError("expected an HTTPS S3 endpoint") from None
        if len(endpoint) > 2048:
            raise ValueError("expected an HTTPS S3 endpoint")
    if location.startswith("s3://"):
        match = re.fullmatch(
            r"s3://([a-z0-9][a-z0-9.-]{1,61}[a-z0-9])((?:/[a-zA-Z0-9_.-]+)*)/?", location
        )
        if not match:
            raise ValueError("expected s3://bucket or s3://bucket/prefix")
        bucket, path = match.groups()
        parts = path.strip("/").split("/") if path.strip("/") else []
        if ".." in bucket or len(path) > 880 or any(part in (".", "..") for part in parts):
            raise ValueError("invalid S3 bucket or prefix")
        if endpoint is not None:
            try:
                url = urlsplit(endpoint)
                port = url.port
            except ValueError:
                raise ValueError("expected an HTTPS S3 endpoint") from None
            if (any(ord(char) <= 0x20 or ord(char) == 0x7f for char in endpoint)
                    or url.scheme != "https" or not url.hostname
                    or url.username is not None or url.query or url.fragment
                    or port == 0):
                raise ValueError("expected an HTTPS S3 endpoint")
        return _S3(bucket, "".join(part + "/" for part in parts), endpoint)
    if not location or "://" in location or endpoint is not None:
        raise ValueError("expected a private directory or s3://bucket/prefix")
    return _Directory(location)


def reference_pack(objects):
    header = encode({"objects": objects, "full": False})
    if len(header) > MAX_HEADER:
        raise ValueError("pack header too large")
    return pack_magic(objects) + len(header).to_bytes(4, "big") + header


def _sizes(objects, full):
    sizes = inventory(objects)
    if full and sum(sizes.values()) > MAX_PACK:
        raise ValueError("pack limit exceeded")
    return sizes


def _require(obj, methods, what):
    if any(not callable(getattr(obj, method, None)) for method in methods):
        raise ValueError(f"expected {what}")


def publish(collection, bucket, full=False) -> str:
    """Upload one verified copy per hash when requested, then publish the pin."""
    if type(full) is not bool:
        raise ValueError("full must be a boolean")
    _require(collection, ("objects", "write_content") if full else ("objects",),
             "a collection")
    return publish_selected(collection, bucket, collection.objects(), full)


def publish_selected(collection, bucket, objects, full=False):
    """Publish an explicit descriptor scope under its canonical reference pin."""
    if type(full) is not bool:
        raise ValueError("full must be a boolean")
    if full:
        _require(collection, ("write_content",), "a collection")
        if not hasattr(collection, "bucket"):
            raise ValueError("expected a collection")
    _require(bucket, ("put",), "a bucket with put")
    if not isinstance(objects, dict):
        raise ValueError("expected a mapping of collection objects")
    manifest = reference_pack(objects)
    pin = cid(manifest)
    scope = digest(pin)
    sizes = _sizes(objects, full)
    if full:
        for key, size in sizes.items():
            with tempfile.TemporaryFile(dir=collection.bucket) as src:
                collection.write_content({"hash": key, "size": size}, src)
                src.seek(0)
                bucket.put(f"blob-{scope}-{digest(key)}", src)
    bucket.put(f"pack-{scope}", io.BytesIO(manifest))
    return pin


def _fetch_manifest(bucket, pin):
    with bucket.get("pack-" + digest(pin)) as src:
        return read_reference(src, pin)[1]


def read_reference(src, expected=None):
    """Validate a reference-only pack and compute its pin without importing it."""
    magic = src.read(len(MAGIC))
    if magic not in (MAGIC, MAGIC_V2):
        raise ValueError("unknown graph pack")
    encoded_length = src.read(4)
    length = int.from_bytes(encoded_length, "big")
    if len(encoded_length) != 4 or not 0 < length <= MAX_HEADER:
        raise ValueError("bad header size")
    data = io.BytesIO()
    copy_exact(src, data, length)
    if src.read(1):
        raise ValueError("trailing data in reference pack")
    raw = data.getvalue()
    pin = cid(magic + encoded_length + raw)
    if expected is not None and pin != expected:
        raise ValueError("manifest digest mismatch")
    header = decode(raw)
    if (not isinstance(header, dict) or not isinstance(header.get("objects"), dict)
            or header.get("full") is not False or set(header) != {"objects", "full"}
            or encode(header) != raw):
        raise ValueError("expected canonical reference pack")
    inventory(header["objects"])
    if magic != pack_magic(header["objects"]):
        raise ValueError("wrong manifest version")
    return pin, header["objects"]


def pull(collection, bucket, pin, full=False) -> int:
    """Merge only the pinned snapshot. Stage all missing bytes before committing."""
    if type(full) is not bool:
        raise ValueError("full must be a boolean")
    methods = ("check_sizes", "insert", "publish")
    if full:
        methods += ("write_content", "stage")
    _require(collection, methods, "a collection")
    if not hasattr(collection, "db") or not hasattr(collection, "bucket"):
        raise ValueError("expected a collection")
    _require(bucket, ("get",), "a bucket with get")
    digest(pin)
    objects = _fetch_manifest(bucket, pin)
    sizes = _sizes(objects, full)
    collection.check_sizes(sizes)
    with tempfile.TemporaryDirectory(dir=collection.bucket) as tmp:
        staged = {}
        if full:
            for key, size in sizes.items():
                try:
                    collection.write_content({"hash": key, "size": size}, None)
                    continue
                except (FileNotFoundError, ValueError):
                    pass
                with bucket.get(f"blob-{digest(pin)}-{digest(key)}") as src:
                    staged[key] = collection.stage(src, size, tmp, key)[1]
                    if src.read(1):
                        raise ValueError("trailing data in bucket payload")
        with collection.db:
            collection.db.execute("BEGIN IMMEDIATE")
            collection.check_sizes(sizes)
            for obj in objects.values():
                collection.insert(obj)
            collection.publish(staged)
    return len(objects)
