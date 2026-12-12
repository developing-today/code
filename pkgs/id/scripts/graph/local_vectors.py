"""On-demand, collection-local Atlas vectors. Never send data to a network service."""
import hashlib
import os
from pathlib import Path
import struct
import subprocess

from atlas_graph import _sha, _unit_vector, _utf8
from collection import decode, encode

MODEL = "Snowflake/snowflake-arctic-embed-m-v2.0@95c2741480856aa9666782eb4afe11959938017f"
DIM = 768
VECTOR = struct.Struct("<768f")
# Bounds (#23641) checked before encoding/hashing/resolving, so
# validation work itself stays bounded. Character length lower-bounds
# UTF-8 byte length, preserving the existing byte caps below.
MAX_TEXTS = 1024
MAX_TEXT_BYTES = 8 << 20
MAX_QUERY_BYTES = 4096
MAX_COMMAND_ARGS = 64
MAX_COMMAND_ARG = 4096


def _is_bound(key, text):
    # Surrogate text is unbound, not a leaked UnicodeEncodeError (#23562).
    try:
        return key == _sha(text)
    except UnicodeEncodeError:
        return False


def _checksum(key, raw):
    return hashlib.sha256(MODEL.encode() + b"\0" + key.encode() + raw).digest()


def _read(db, key):
    row = db.execute(
        "SELECT vector,checksum FROM graph_vectors WHERE model=? AND text_sha256=?",
        (MODEL, key),
    ).fetchone()
    if not row:
        return None
    raw, checksum = row
    if not isinstance(raw, bytes) or len(raw) != VECTOR.size or _checksum(key, raw) != checksum:
        return None
    return list(VECTOR.unpack(raw))


def _invoke(command, request):
    if isinstance(command, (str, bytes)) or not isinstance(command, (list, tuple)) \
            or not command or len(command) > MAX_COMMAND_ARGS:
        raise ValueError("expected a non-empty helper command")
    args = []
    for arg in command:
        try:
            value = os.fspath(arg)
        except TypeError:
            raise ValueError("expected string helper command arguments") from None
        if not isinstance(value, str) or not value or len(value) > MAX_COMMAND_ARG \
                or "\0" in value:
            raise ValueError("expected string helper command arguments")
        _utf8(value, "expected string helper command arguments")
        args.append(str(Path(value).resolve()))
    try:
        result = subprocess.run(
            args, input=encode(request),
            capture_output=True, timeout=300, check=True,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError(
            "Atlas embedding failed. Check the helper, pinned model, runtime and 8192-token limit."
        ) from error
    if len(result.stdout) > 32 << 20:
        raise ValueError("embedding response too large")
    return decode(result.stdout)


def generate(db, command, texts, query):
    """Load exact matches and generate all remaining vectors with one process."""
    if not callable(getattr(db, "execute", None)) \
            or not callable(getattr(db, "executemany", None)):
        raise ValueError("expected a database connection")
    if not isinstance(query, str) or len(query) > MAX_QUERY_BYTES \
            or not query.strip() \
            or len(_utf8(query, "expected a nonempty query up to 4096 bytes")) \
            > MAX_QUERY_BYTES:
        raise ValueError("expected a nonempty query up to 4096 bytes")
    if not isinstance(texts, dict):
        raise ValueError("document keys must be the SHA-256 of their text")
    # Count/character-length caps first (#23641): hashing or encoding
    # an oversized batch to reject it would itself be unbounded work.
    if len(texts) > MAX_TEXTS or any(
            isinstance(text, str) and len(text) > MAX_TEXT_BYTES
            for text in texts.values()) or sum(
            len(text) for text in texts.values()
            if isinstance(text, str)) > MAX_TEXT_BYTES:
        raise ValueError("local embedding supports 1024 distinct texts and 8 MiB total")
    if any(not isinstance(text, str) or not _is_bound(key, text)
           for key, text in texts.items()):
        raise ValueError("document keys must be the SHA-256 of their text")
    if sum(len(t.encode()) for t in texts.values()) > MAX_TEXT_BYTES:
        raise ValueError("local embedding supports 1024 distinct texts and 8 MiB total")
    db.execute("""CREATE TABLE IF NOT EXISTS graph_vectors(
        model TEXT NOT NULL, text_sha256 TEXT NOT NULL, vector BLOB NOT NULL,
        checksum BLOB NOT NULL, PRIMARY KEY(model, text_sha256))""")
    documents = {}
    missing = {}
    for key, text in sorted(texts.items()):
        row = _read(db, key)
        if row is None:
            missing[key] = text
        else:
            documents[key] = row
    reply = _invoke(command, {"query": query, "documents": list(missing.values())})
    if (not isinstance(reply, dict) or set(reply) != {"model", "query_sha256", "query", "documents"}
            or reply["model"] != MODEL or reply["query_sha256"] != _sha(query)
            or not isinstance(reply["documents"], dict)
            or reply["documents"].keys() != missing.keys()):
        raise ValueError("unexpected Atlas model, query or document set")
    _unit_vector(reply["query"], DIM)
    writes = []
    for key, values in reply["documents"].items():
        _unit_vector(values, DIM)
        raw = VECTOR.pack(*values)
        # Use identical f32 values before and after a cache hit.
        documents[key] = list(VECTOR.unpack(raw))
        writes.append((MODEL, key, raw, _checksum(key, raw)))
    with db:
        db.executemany("INSERT OR REPLACE INTO graph_vectors VALUES (?,?,?,?)", writes)
    return {**reply, "documents": documents}
