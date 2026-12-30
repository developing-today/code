"""A portable, single-reader ID collection. Object identity never includes placement."""
import io
import json
import math
import os
from pathlib import Path
import re
import sqlite3
import stat
import tempfile
from contextlib import contextmanager

from blake3 import blake3

PREFIX = "content/raw-blake3-256."
MAGIC = b"id.graph-pack/v1\n"
MAGIC_V2 = b"id.graph-pack/v2\n"


def pack_magic(objects):
    if not isinstance(objects, dict) or not all(
            isinstance(o, dict) for o in objects.values()):
        raise ValueError("expected an object inventory")
    if any(o.get("kind") == "property" or "undirected" in o for o in objects.values()):
        return MAGIC_V2
    return MAGIC


MAX_HEADER = 8 << 20
# The largest integer every implementation reads exactly (JavaScript's
# Number.MAX_SAFE_INTEGER). A full pack still carries at most MAX_PACK.
MAX_PAYLOAD = (1 << 53) - 1
MAX_PACK = 4 << 30
MAX_INLINE = 1 << 20
CHUNK = 1 << 16


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON key")
    return result


def _finite_float(text):
    value = float(text)
    if not math.isfinite(value):
        raise ValueError("non-finite JSON number")
    return value


def _reject_constant(name):
    raise ValueError("non-finite JSON number")


def decode(data):
    if not isinstance(data, (bytes, bytearray, memoryview)):
        raise ValueError("expected encoded JSON bytes")
    try:
        text = bytes(data).decode("utf-8")
    except UnicodeDecodeError:
        raise ValueError("expected UTF-8 encoded JSON bytes") from None
    try:
        return json.loads(text, object_pairs_hook=unique,
                          parse_constant=_reject_constant, parse_float=_finite_float)
    except RecursionError:
        raise ValueError("encoded JSON is nested too deeply") from None


def encode(value):
    try:
        return json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False,
                          separators=(",", ":")).encode("utf-8")
    except (TypeError, UnicodeEncodeError, RecursionError, ValueError) as error:
        raise ValueError("expected a JSON-encodable value") from error


def cid(data):
    if not isinstance(data, (bytes, bytearray, memoryview)):
        raise ValueError("expected content bytes")
    return PREFIX + blake3(bytes(data)).hexdigest()


def digest(key):
    if not isinstance(key, str) or not re.fullmatch(r"content/raw-blake3-256\.[0-9a-f]{64}", key):
        raise ValueError("expected a canonical raw BLAKE3 ID")
    return key[len(PREFIX):]


def _utf8_len(value):
    try:
        return len(value.encode("utf-8"))
    except UnicodeEncodeError:
        return None


def label(value, limit=1024, *, exact=False):
    if type(limit) is not int or not 1 <= limit <= 1024 * 1024:
        raise ValueError("missing or oversized label")
    size = _utf8_len(value) if isinstance(value, str) else None
    if size is None or not value.strip() or size > limit:
        raise ValueError("missing or oversized label")
    # Exact-spelling keys (relation, property key, source locator)
    # refuse padded spellings (#23661): " cites" would otherwise be a
    # lookalike key distinct from "cites" in exact-match lookups, the
    # same class as names.py padded labels (#23646). Display text
    # (file label, link note) keeps accepting padded prose.
    if exact and value != value.strip():
        raise ValueError("missing or oversized label")


def _sources(sources):
    if (not isinstance(sources, (list, tuple)) or len(sources) > 64
            or not all(isinstance(source, str) for source in sources)):
        raise ValueError("sources must be a list of at most 64 strings")
    for source in sources:
        label(source, exact=True)
    return sorted(set(sources))


def _require_bool(value, name):
    if type(value) is not bool:
        raise ValueError(name + " must be a boolean")


def _require_path(value, name):
    if not isinstance(value, (str, os.PathLike)):
        raise ValueError(name + " must be a path")
    text = os.fspath(value)
    size = _utf8_len(text) if isinstance(text, str) else None
    if not isinstance(text, str) or not text or "\0" in text \
            or size is None or size > 4096:
        raise ValueError(name + " must be a non-empty path of at most 4096 bytes")
    return Path(text)


def _require_regular_file(path, name):
    # Stat before opening (#23639): opening a FIFO blocks until a writer
    # appears, and directories/devices/missing paths must fail closed
    # with ValueError, never leak an OSError subclass.
    try:
        mode = path.stat().st_mode
    except OSError:
        raise ValueError(name + " must be a regular file") from None
    if not stat.S_ISREG(mode):
        raise ValueError(name + " must be a regular file")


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
            label(source, exact=True)
        if obj["sources"] != sorted(set(obj["sources"])):
            raise ValueError("noncanonical sources")
    elif kind == "link":
        required = {"kind", "from", "to", "relation", "note"}
        if set(obj) not in (required, required | {"undirected"}):
            raise ValueError("bad link fields")
        if "undirected" in obj and (
            obj["undirected"] is not True or not isinstance(obj["from"], str)
            or not isinstance(obj["to"], str) or obj["from"] > obj["to"]
        ):
            raise ValueError("expected canonical undirected endpoints")
        digest(obj["from"])
        digest(obj["to"])
        label(obj["relation"], 128, exact=True)
        if obj["note"] != "":
            label(obj["note"], 4096)
    elif kind == "property" and set(obj) == {"kind", "subject", "key", "value"}:
        digest(obj["subject"])
        label(obj["key"], 128, exact=True)
        value = obj["value"]
        if not (type(value) is bool or (type(value) is int and abs(value) < 2**53)
                or (isinstance(value, str) and _utf8_len(value) is not None
                    and _utf8_len(value) <= 4096)):
            raise ValueError("expected boolean, safe integer or string up to 4096 bytes")
    else:
        raise ValueError("unknown descriptor")
    return cid(encode(obj))


def inventory(objects):
    if not isinstance(objects, dict):
        raise ValueError("expected an object inventory")
    sizes = {}
    for key, obj in objects.items():
        if validate(obj) != key:
            raise ValueError("descriptor digest mismatch")
        if obj["kind"] == "file":
            if sizes.setdefault(obj["hash"], obj["size"]) != obj["size"]:
                raise ValueError("inconsistent content sizes")
        elif obj["kind"] == "property":
            if obj["subject"] not in objects:
                raise ValueError("unresolved property subject")
        elif obj["from"] not in objects or obj["to"] not in objects:
            raise ValueError("unresolved link")
    return dict(sorted(sizes.items()))


def reference_pack(objects):
    header = encode({"objects": objects, "full": False})
    if len(header) > MAX_HEADER:
        raise ValueError("pack header too large")
    return pack_magic(objects) + len(header).to_bytes(4, "big") + header


def copy_exact(src, dst, size):
    if type(size) is not int or not 0 <= size <= MAX_PAYLOAD:
        raise ValueError("bad size")
    if not callable(getattr(src, "read", None)):
        raise ValueError("expected a readable content stream")
    if dst is not None and not callable(getattr(dst, "write", None)):
        raise ValueError("expected a writable content stream")
    hasher = blake3()
    while size:
        block = src.read(min(size, CHUNK))
        if not isinstance(block, (bytes, bytearray, memoryview)):
            raise ValueError("expected bytes from content stream")
        if not block:
            raise ValueError("truncated content")
        if len(block) > size:
            raise ValueError("content stream returned more than requested")
        hasher.update(block)
        if dst is not None:
            dst.write(block)
        size -= len(block)
    return PREFIX + hasher.hexdigest()


class Collection:
    def __init__(self, root, inline=4096):
        if type(inline) is not int or not 0 <= inline <= MAX_INLINE:
            raise ValueError("inline threshold must be 0..1048576 bytes")
        root = _require_path(root, "root")
        self.inline = inline
        # parents=True applies the requested mode only to the last component.
        # SQLite holds annotation text and inline bytes in the collection root.
        # Filesystem-shape roots (existing file, file parent, bucket or
        # database replaced by a directory) fail closed (#23639).
        try:
            root.mkdir(parents=True, exist_ok=True, mode=0o700)
            self.bucket = root / "blobs"
            self.bucket.mkdir(parents=True, exist_ok=True, mode=0o700)
            self.db = sqlite3.connect(root / "graph.sqlite3")
        except (OSError, sqlite3.Error):
            raise ValueError("expected a collection directory") from None
        # Expression indexes backfill on first open, including legacy databases.
        # SQLite maintains them transactionally even for older writers. Cast the
        # stored UTF-8 BLOB explicitly rather than relying on JSON BLOB coercion.
        try:
            self._create_schema()
        except sqlite3.Error:
            self.db.close()
            raise ValueError("expected a collection directory") from None

    def _create_schema(self):
        self.db.executescript("""
            CREATE TABLE IF NOT EXISTS objects(id TEXT PRIMARY KEY, descriptor BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS cache(hash TEXT PRIMARY KEY, data BLOB);
            CREATE INDEX IF NOT EXISTS graph_from ON objects(
                json_extract(CAST(descriptor AS TEXT), '$.from'),
                json_extract(CAST(descriptor AS TEXT), '$.relation'))
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
            CREATE INDEX IF NOT EXISTS graph_to ON objects(
                json_extract(CAST(descriptor AS TEXT), '$.to'),
                json_extract(CAST(descriptor AS TEXT), '$.relation'))
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
            CREATE INDEX IF NOT EXISTS graph_relation ON objects(
                json_extract(CAST(descriptor AS TEXT), '$.relation'))
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
            CREATE INDEX IF NOT EXISTS graph_subject ON objects(
                json_extract(CAST(descriptor AS TEXT), '$.subject'),
                json_extract(CAST(descriptor AS TEXT), '$.key'))
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property';
            CREATE INDEX IF NOT EXISTS graph_hash ON objects(
                json_extract(CAST(descriptor AS TEXT), '$.hash'))
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file';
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
                   sources=_sources(sources), format=fmt)
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            validate(obj)
            self.check_sizes({key: size})
            return self.insert(obj)

    def check_sizes(self, sizes):
        if not isinstance(sizes, dict):
            raise ValueError("expected a mapping of content hashes to sizes")
        for key, size in sizes.items():
            digest(key)
            if type(size) is not int or not 0 <= size <= MAX_PAYLOAD:
                raise ValueError("bad size")
            conflict = self.db.execute("""
                SELECT 1 FROM objects
                WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
                  AND json_extract(CAST(descriptor AS TEXT), '$.hash')=?
                  AND json_extract(CAST(descriptor AS TEXT), '$.size')<>? LIMIT 1
            """, (key, size)).fetchone()
            if conflict:
                raise ValueError("content size conflicts with local reference")

    def annotate(self, subject, key, value):
        with self.db:
            digest(subject)
            if not self.db.execute("SELECT 1 FROM objects WHERE id=?", (subject,)).fetchone():
                raise ValueError("unknown subject")
            return self.insert(dict(kind="property", subject=subject, key=key, value=value))

    def link(self, subject, relation, target, note="", *, undirected=False):
        _require_bool(undirected, "undirected")
        digest(subject)
        digest(target)
        with self.db:
            for key in (subject, target):
                if not self.db.execute("SELECT 1 FROM objects WHERE id=?", (key,)).fetchone():
                    raise ValueError("unknown object")
            obj = {"kind": "link", "from": subject, "relation": relation,
                   "to": target, "note": note}
            if undirected:
                obj["undirected"] = True
                obj["from"], obj["to"] = sorted((subject, target))
            return self.insert(obj)

    def stage(self, stream, size, tmp, expected=None):
        if type(size) is not int or not 0 <= size <= MAX_PAYLOAD:
            raise ValueError("payload too large")
        if not callable(getattr(stream, "read", None)):
            raise ValueError("expected a readable content stream")
        if expected is not None:
            digest(expected)
        tmp = _require_path(tmp, "tmp")
        try:
            out = tempfile.NamedTemporaryFile(dir=tmp, delete=False)
        except OSError:
            raise ValueError("tmp must be a directory") from None
        try:
            with out:
                key = copy_exact(stream, out, size)
            if expected is not None and key != expected:
                raise ValueError("content digest mismatch")
        except BaseException:
            Path(out.name).unlink(missing_ok=True)
            raise
        return key, Path(out.name)

    def publish(self, staged):
        if not isinstance(staged, dict):
            raise ValueError("expected a mapping of content hashes to staged paths")
        for key, path in staged.items():
            digest(key)
            path = _require_path(path, "staged path")
            _require_regular_file(path, "staged path")
            data = None
            try:
                if path.stat().st_size <= self.inline:
                    data = path.read_bytes()
                else:
                    os.replace(path, self.bucket / digest(key))
            except OSError:
                raise ValueError("staged path must be a readable regular file") from None
            self.db.execute("INSERT OR REPLACE INTO cache VALUES (?,?)", (key, data))

    def add(self, path, name=None, sources=(), fmt="bytes", expected=None):
        """Attach a file, or hydrate an existing reference with exact bytes."""
        sources = _sources(sources)
        path = _require_path(path, "path")
        _require_regular_file(path, "path")
        with tempfile.TemporaryDirectory(dir=self.bucket) as tmp, path.open("rb") as src:
            size = os.fstat(src.fileno()).st_size
            key, staged = self.stage(src, size, tmp, expected)
            if src.read(1):
                raise ValueError("input grew during read")
            with self.db:
                self.db.execute("BEGIN IMMEDIATE")
                if expected is not None and not self.db.execute("""
                    SELECT 1 FROM objects
                    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
                      AND json_extract(CAST(descriptor AS TEXT), '$.hash')=? LIMIT 1
                """, (expected,)).fetchone():
                    raise ValueError("unknown reference")
                self.check_sizes({key: size})
                obj = None
                if expected is None:
                    obj = dict(kind="file", hash=key, size=size,
                               label=name or path.name, sources=sources, format=fmt)
                    # Validate before publish: the bucket replace does not
                    # roll back with the transaction, so a rejected add
                    # would otherwise leave an orphan payload (#23408).
                    validate(obj)
                self.publish({key: staged})
                if expected is not None:
                    return key
                return self.insert(obj)

    def placement(self, key):
        digest(key)
        row = self.db.execute("SELECT data IS NULL FROM cache WHERE hash=?", (key,)).fetchone()
        if not row or (row[0] and not (self.bucket / digest(key)).is_file()):
            return "missing"
        return "bucket" if row[0] else "inline"

    def write_content(self, obj, dst):
        if not isinstance(obj, dict):
            raise ValueError("expected a file descriptor")
        key = obj.get("hash")
        digest(key)
        if type(obj.get("size")) is not int or not 0 <= obj["size"] <= MAX_PAYLOAD:
            raise ValueError("bad size")
        row = self.db.execute("SELECT data FROM cache WHERE hash=?", (key,)).fetchone()
        if not row:
            raise ValueError("missing content " + key)
        with (io.BytesIO(row[0]) if row[0] is not None else
              (self.bucket / digest(key)).open("rb")) as src:
            if copy_exact(src, dst, obj["size"]) != key or src.read(1):
                raise ValueError("corrupt cache " + key)

    def read(self, obj):
        if not isinstance(obj, dict) or type(obj.get("size")) is not int \
                or not 0 <= obj["size"] <= MAX_PAYLOAD:
            raise ValueError("expected a file descriptor with a valid size")
        if obj["size"] > MAX_INLINE:
            raise ValueError("projection limited to 1 MiB per document")
        data = io.BytesIO()
        self.write_content(obj, data)
        return data.getvalue()

    def missing(self):
        """Ask for only absent or damaged hashes, never paths or private labels."""
        return self.missing_from(self.objects())

    def missing_from(self, objects):
        result = []
        for key, size in inventory(objects).items():
            try:
                self.write_content(dict(hash=key, size=size), None)
            except (FileNotFoundError, ValueError):
                result.append(key)
        return result

    def pack(self, path, full=False, only=None, requested=None):
        """One canonical header, followed by unique raw payloads in hash order."""
        _require_bool(full, "full")
        if only is not None and requested is not None:
            raise ValueError("expected only one of only and requested")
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
        return self.pack_selected(path, objects, full)

    def pack_selected(self, path, objects, full=False):
        """Write a closed selection without widening it to other aliases."""
        _require_bool(full, "full")
        sizes = inventory(objects)
        header = encode({"objects": objects, "full": full})
        if len(header) > MAX_HEADER or (full and sum(sizes.values()) > MAX_PACK):
            raise ValueError("pack limit exceeded")
        with exclusive_output(path) as out:
            out.write(pack_magic(objects) + len(header).to_bytes(4, "big") + header)
            if full:
                for key, size in sizes.items():
                    self.write_content(dict(hash=key, size=size), out)
        return len(objects)

    def unpack(self, path, *, expect_pin=None, require_full=False):
        _require_bool(require_full, "require_full")
        if expect_pin is not None:
            digest(expect_pin)
        path = _require_path(path, "path")
        _require_regular_file(path, "path")
        with path.open("rb") as src, tempfile.TemporaryDirectory(dir=self.bucket) as tmp:
            magic = src.read(len(MAGIC))
            if magic not in (MAGIC, MAGIC_V2):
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
            if magic != pack_magic(objects):
                raise ValueError("wrong pack version for descriptors")
            if expect_pin is not None and cid(reference_pack(objects)) != expect_pin:
                raise ValueError("pack does not match the expected reference pin")
            if require_full and not header["full"]:
                raise ValueError("expected a full response pack")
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
    path = _require_path(path, "path")
    try:
        tmp = tempfile.TemporaryDirectory(dir=path.parent)
    except OSError:
        raise ValueError("expected an output path in an existing directory") from None
    with tmp:
        with tempfile.NamedTemporaryFile(dir=tmp.name, delete=False) as out:
            yield out
        try:
            os.link(out.name, path)
        except OSError:
            raise ValueError(
                "expected an output path that does not already exist") from None
