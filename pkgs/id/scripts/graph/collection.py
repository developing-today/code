"""A portable, single-reader ID collection. Object identity never includes placement."""
import io
import json
import os
from pathlib import Path
import re
import sqlite3
import tempfile
from contextlib import contextmanager

from blake3 import blake3

PREFIX = "content/raw-blake3-256."
MAGIC = b"id.graph-pack/v1\n"
MAX_HEADER = 8 << 20
MAX_PAYLOAD = 1 << 30
MAX_PACK = 4 << 30
MAX_INLINE = 1 << 20
CHUNK = 1 << 16


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON key")
    return result


def decode(data):
    return json.loads(data.decode("utf-8"), object_pairs_hook=unique)


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False,
                      separators=(",", ":")).encode("utf-8")


def cid(data):
    return PREFIX + blake3(data).hexdigest()


def digest(key):
    if not isinstance(key, str) or not re.fullmatch(r"content/raw-blake3-256\.[0-9a-f]{64}", key):
        raise ValueError("expected a canonical raw BLAKE3 ID")
    return key[len(PREFIX):]


def label(value, limit=1024):
    if not isinstance(value, str) or not value.strip() or len(value.encode()) > limit:
        raise ValueError("missing or oversized label")


def validate(obj):
    if not isinstance(obj, dict):
        raise ValueError("expected a descriptor")
    kind = obj.get("kind")
    if kind == "file" and set(obj) == {"kind", "hash", "size", "label", "sources", "format"}:
        digest(obj["hash"])
        if type(obj["size"]) is not int or not 0 <= obj["size"] <= MAX_PAYLOAD:
            raise ValueError("bad size")
        if obj["format"] not in ("bytes", "text", "json", "record"):
            raise ValueError("unknown format")
        label(obj["label"])
        if not isinstance(obj["sources"], list) or len(obj["sources"]) > 64:
            raise ValueError("bad sources")
        for source in obj["sources"]:
            label(source)
        if obj["sources"] != sorted(set(obj["sources"])):
            raise ValueError("noncanonical sources")
    elif kind == "link" and set(obj) == {"kind", "from", "to", "relation", "note"}:
        digest(obj["from"])
        digest(obj["to"])
        label(obj["relation"], 128)
        if obj["note"] != "":
            label(obj["note"], 4096)
    else:
        raise ValueError("unknown descriptor")
    return cid(encode(obj))


def inventory(objects):
    sizes = {}
    for key, obj in objects.items():
        if validate(obj) != key:
            raise ValueError("descriptor digest mismatch")
        if obj["kind"] == "file":
            if sizes.setdefault(obj["hash"], obj["size"]) != obj["size"]:
                raise ValueError("inconsistent content sizes")
        elif obj["from"] not in objects or obj["to"] not in objects:
            raise ValueError("unresolved link")
    return dict(sorted(sizes.items()))


def copy_exact(src, dst, size):
    hasher = blake3()
    while size:
        block = src.read(min(size, CHUNK))
        if not block:
            raise ValueError("truncated content")
        hasher.update(block)
        if dst is not None:
            dst.write(block)
        size -= len(block)
    return PREFIX + hasher.hexdigest()


class Collection:
    def __init__(self, root, inline=4096):
        if not 0 <= inline <= MAX_INLINE:
            raise ValueError("inline threshold must be 0..1048576 bytes")
        self.inline = inline
        # parents=True applies the requested mode only to the last component.
        # SQLite holds annotation text and inline bytes in the collection root.
        Path(root).mkdir(parents=True, exist_ok=True, mode=0o700)
        self.bucket = Path(root) / "blobs"
        self.bucket.mkdir(parents=True, exist_ok=True, mode=0o700)
        self.db = sqlite3.connect(Path(root) / "graph.sqlite3")
        self.db.executescript("""
            CREATE TABLE IF NOT EXISTS objects(id TEXT PRIMARY KEY, descriptor BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS cache(hash TEXT PRIMARY KEY, data BLOB);
        """)

    def close(self):
        self.db.close()

    def objects(self):
        return {key: decode(data) for key, data in
                self.db.execute("SELECT id,descriptor FROM objects ORDER BY id")}

    def insert(self, obj):
        key = validate(obj)
        self.db.execute("INSERT OR IGNORE INTO objects VALUES (?,?)", (key, encode(obj)))
        return key

    def reference(self, key, size, name, sources, fmt):
        obj = dict(kind="file", hash=key, size=size, label=name,
                   sources=sorted(set(sources)), format=fmt)
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            validate(obj)
            self.check_sizes({key: size})
            return self.insert(obj)

    def check_sizes(self, sizes):
        for key, size in inventory(self.objects()).items():
            if key in sizes and size != sizes[key]:
                raise ValueError("content size conflicts with local reference")

    def link(self, subject, relation, target, note=""):
        with self.db:
            for key in (subject, target):
                if not self.db.execute("SELECT 1 FROM objects WHERE id=?", (key,)).fetchone():
                    raise ValueError("unknown object")
            return self.insert({"kind": "link", "from": subject, "relation": relation,
                                "to": target, "note": note})

    def stage(self, stream, size, tmp, expected=None):
        if not 0 <= size <= MAX_PAYLOAD:
            raise ValueError("payload too large")
        with tempfile.NamedTemporaryFile(dir=tmp, delete=False) as out:
            key = copy_exact(stream, out, size)
        if expected is not None and key != expected:
            raise ValueError("content digest mismatch")
        return key, Path(out.name)

    def publish(self, staged):
        for key, path in staged.items():
            data = None
            if path.stat().st_size <= self.inline:
                data = path.read_bytes()
            else:
                os.replace(path, self.bucket / digest(key))
            self.db.execute("INSERT OR REPLACE INTO cache VALUES (?,?)", (key, data))

    def add(self, path, name=None, sources=(), fmt="bytes", expected=None):
        """Attach a file, or hydrate an existing reference with exact bytes."""
        path = Path(path)
        with tempfile.TemporaryDirectory(dir=self.bucket) as tmp, path.open("rb") as src:
            size = os.fstat(src.fileno()).st_size
            key, staged = self.stage(src, size, tmp, expected)
            if src.read(1):
                raise ValueError("input grew during read")
            with self.db:
                self.db.execute("BEGIN IMMEDIATE")
                sizes = inventory(self.objects())
                if expected is not None and expected not in sizes:
                    raise ValueError("unknown reference")
                if sizes.get(key, size) != size:
                    raise ValueError("content size mismatch")
                self.publish({key: staged})
                if expected is not None:
                    return key
                return self.insert(dict(kind="file", hash=key, size=size, label=name or path.name,
                                        sources=sorted(set(sources)), format=fmt))

    def placement(self, key):
        row = self.db.execute("SELECT data IS NULL FROM cache WHERE hash=?", (key,)).fetchone()
        if not row or (row[0] and not (self.bucket / digest(key)).is_file()):
            return "missing"
        return "bucket" if row[0] else "inline"

    def write_content(self, obj, dst):
        key = obj["hash"]
        row = self.db.execute("SELECT data FROM cache WHERE hash=?", (key,)).fetchone()
        if not row:
            raise ValueError("missing content " + key)
        with (io.BytesIO(row[0]) if row[0] is not None else
              (self.bucket / digest(key)).open("rb")) as src:
            if copy_exact(src, dst, obj["size"]) != key or src.read(1):
                raise ValueError("corrupt cache " + key)

    def read(self, obj):
        if obj["size"] > MAX_INLINE:
            raise ValueError("projection limited to 1 MiB per document")
        data = io.BytesIO()
        self.write_content(obj, data)
        return data.getvalue()

    def missing(self):
        """Ask for only absent or damaged hashes, never paths or private labels."""
        result = []
        for key, size in inventory(self.objects()).items():
            try:
                self.write_content(dict(hash=key, size=size), None)
            except (FileNotFoundError, ValueError):
                result.append(key)
        return result

    def pack(self, path, full=False, only=None, requested=None):
        """One canonical header, followed by unique raw payloads in hash order."""
        objects = self.objects()
        if only is not None or requested is not None:
            hashes = [only] if only is not None else requested
            if not isinstance(hashes, list) or len(hashes) > 50000:
                raise ValueError("expected a list of requested hashes")
            for key in hashes:
                digest(key)
            wanted = set(hashes)
            objects = {i: o for i, o in objects.items() if o.get("hash") in wanted}
            if set(inventory(objects)) != wanted:
                raise ValueError("unknown requested hash")
        sizes = inventory(objects)
        header = encode({"objects": objects, "full": full})
        if len(header) > MAX_HEADER or (full and sum(sizes.values()) > MAX_PACK):
            raise ValueError("pack limit exceeded")
        with exclusive_output(path) as out:
            out.write(MAGIC + len(header).to_bytes(4, "big") + header)
            if full:
                for key, size in sizes.items():
                    self.write_content(dict(hash=key, size=size), out)
        return len(objects)

    def unpack(self, path):
        with Path(path).open("rb") as src, tempfile.TemporaryDirectory(dir=self.bucket) as tmp:
            if src.read(len(MAGIC)) != MAGIC:
                raise ValueError("unknown graph pack")
            length = int.from_bytes(src.read(4), "big")
            if not 0 < length <= MAX_HEADER:
                raise ValueError("bad header size")
            raw = src.read(length)
            header = decode(raw)
            if (not isinstance(header, dict) or set(header) != {"objects", "full"}
                    or not isinstance(header["objects"], dict) or type(header["full"]) is not bool
                    or len(raw) != length or encode(header) != raw):
                raise ValueError("invalid graph pack header")
            objects = header["objects"]
            sizes = inventory(objects)
            staged = {}
            if header["full"]:
                if sum(sizes.values()) > MAX_PACK:
                    raise ValueError("pack limit exceeded")
                for key, size in sizes.items():
                    staged[key] = self.stage(src, size, tmp, key)[1]
            if src.read(1):
                raise ValueError("trailing data")
            with self.db:
                self.db.execute("BEGIN IMMEDIATE")
                self.check_sizes(sizes)
                for obj in objects.values():
                    self.insert(obj)
                self.publish(staged)
            return len(objects)


@contextmanager
def exclusive_output(path):
    """Publish only completed exports, without replacing an existing file."""
    path = Path(path)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        with tempfile.NamedTemporaryFile(dir=tmp, delete=False) as out:
            yield out
        os.link(out.name, path)
