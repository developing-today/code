"""Use one explicitly selected, unexpired signed graph record as a name policy."""
import io
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from collection import MAX_INLINE, cid, decode, digest, validate
from names import resolve, validate_policy


def _object(objects, key, fmt):
    digest(key)
    obj = objects.get(key)
    if not obj or validate(obj) != key or obj.get("format") != fmt:
        raise ValueError("missing or invalid " + fmt + " descriptor")
    return obj


def _policy(collection, objects, key, owner):
    policy = decode(collection.read(_object(objects, key, "json")))
    validate_policy(policy)
    if set(policy) != {owner}:
        raise ValueError("policy must describe the selected owner only")
    return policy


def _owner(owner):
    if not isinstance(owner, str) or not re.fullmatch("[0-9a-f]{64}", owner):
        raise ValueError("expected a lowercase owner public key")


def _expiry(value, now):
    if (not isinstance(value, str) or isinstance(now, bool)
            or not isinstance(now, (int, float))
            or not re.fullmatch("[1-9][0-9]{0,19}", value)
            or not now < int(value) < 2**64):
        raise ValueError("expected an unexpired Unix timestamp in seconds")


def _path(value, label):
    try:
        value = os.fspath(value)
    except TypeError:
        raise ValueError(f"expected a {label} path") from None
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"expected a {label} path")
    return Path(value)


def _run(command, data):
    try:
        return subprocess.run(command, input=data, capture_output=True,
                              check=True, timeout=15).stdout
    except (OSError, subprocess.SubprocessError) as error:
        raise ValueError("native policy signing or verification failed") from error


def _require_collection(collection, methods):
    if not all(callable(getattr(collection, m, None)) for m in methods):
        raise ValueError("expected a collection with " + "/".join(methods))


def sign(collection, key, owner, expires, signer, key_file):
    """The Rust signer checks the key and signs the verified descriptor address."""
    _require_collection(
        collection, ("objects", "read", "stage", "check_sizes", "publish", "insert"))
    if not hasattr(collection, "bucket") or not hasattr(collection, "db"):
        raise ValueError("expected a collection with bucket/db")
    _owner(owner)
    _expiry(expires, time.time())
    signer, key_file = _path(signer, "signer"), _path(key_file, "key file")
    _policy(collection, collection.objects(), key, owner)
    raw = _run([str(signer.resolve()), str(key_file.absolute()), owner, key, expires], b"")
    if not 0 < len(raw) <= MAX_INLINE:
        raise ValueError("unexpected envelope size")
    with tempfile.TemporaryDirectory(dir=collection.bucket) as tmp:
        content, path = collection.stage(io.BytesIO(raw), len(raw), tmp)
        with collection.db:
            collection.db.execute("BEGIN IMMEDIATE")
            collection.check_sizes({content: len(raw)})
            collection.publish({content: path})
            return collection.insert(dict(kind="file", hash=content, size=len(raw),
                                          label="names.cbor", sources=[], format="record"))


def _binding(record, content, owner, now):
    expected = {
        "schema": "id.graph-export/v1", "record": content, "graph": owner,
        "context": "id/graph-names/v1", "key": owner, "signer": owner,
        "suite": "ed25519", "domain": "id/graph-record", "source_record": None,
        "subject": None, "predecessor": None,
    }
    if not isinstance(record, dict) or any(
        k not in record or record[k] != value for k, value in expected.items()
    ):
        raise ValueError("record does not bind this owner and namespace")
    rows = record.get("triples")
    if (not isinstance(rows, list) or len(rows) != 1 or not isinstance(rows[0], list)
            or len(rows[0]) != 3 or not all(isinstance(t, dict) for t in rows[0])):
        raise ValueError("expected exactly one binding")
    subject, predicate, target = rows[0]
    prefix = "id/names-until/"
    encoded = predicate.get("hex")
    if not isinstance(encoded, str):
        raise ValueError("missing expiry predicate")
    relation = bytes.fromhex(encoded).decode("ascii")
    if (subject != {"kind": "typed", "tag": 1, "hex": owner}
            or predicate != {"kind": "typed", "tag": 1, "hex": relation.encode().hex()}
            or not relation.startswith(prefix) or target.get("kind") != "content"
            or set(target) != {"kind", "id"}):
        raise ValueError("invalid namespace binding")
    _expiry(relation[len(prefix):], now)
    digest(target["id"])
    return target["id"]


def lookup(collection, owner, pin, name, verifier):
    """Never search for a replacement pin or fall back to another owner."""
    _require_collection(collection, ("objects", "read"))
    _owner(owner)
    verifier = _path(verifier, "verifier")
    objects = collection.objects()
    raw = collection.read(_object(objects, pin, "record"))
    record = decode(_run([str(verifier.resolve())], raw))
    key = _binding(record, cid(raw), owner, time.time())
    policy = _policy(collection, objects, key, owner)
    return resolve(policy, owner, name, set(objects))
