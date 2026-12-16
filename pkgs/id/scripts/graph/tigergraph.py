"""Offline TigerGraph interchange. Schema and queries never contain supplied text."""

import os
from pathlib import Path

from collection import encode, inventory

MAX_CSV = 32 << 20

# Reify each link so parallel facts and links to links survive a GSQL load.
# One input row creates the object vertex and its zero to two incidence edges.
SCHEMA = """CREATE VERTEX IdObject (objectId STRING PRIMARY KEY, objKind STRING, linkMode STRING, contentHash STRING, nameHex STRING, valueJsonHex STRING, descriptorHex STRING)
CREATE DIRECTED EDGE IdTail (FROM IdObject, TO IdObject)
CREATE DIRECTED EDGE IdHead (FROM IdObject, TO IdObject)
CREATE DIRECTED EDGE IdPeer (FROM IdObject, TO IdObject)
CREATE DIRECTED EDGE IdHasProperty (FROM IdObject, TO IdObject)
CREATE GRAPH IdCollection (IdObject, IdTail, IdHead, IdPeer, IdHasProperty)
CREATE LOADING JOB loadIdCollection FOR GRAPH IdCollection {
  DEFINE FILENAME idFile;
  LOAD idFile
    TO VERTEX IdObject VALUES ($0, $1, $2, $3, $4, $5, $6),
    TO EDGE IdTail VALUES ($7, $0) WHERE $2 == "directed",
    TO EDGE IdHead VALUES ($0, $8) WHERE $2 == "directed",
    TO EDGE IdPeer VALUES ($0, $7) WHERE $2 == "symmetric",
    TO EDGE IdPeer VALUES ($0, $8) WHERE $2 == "symmetric" AND $7 != $8,
    TO EDGE IdHasProperty VALUES ($7, $0) WHERE $1 == "property"
    USING SEPARATOR=",";
}
"""

QUERIES = """INTERPRET QUERY () FOR GRAPH IdCollection SYNTAX v2 {
  items = {IdObject.*};
  annotations = SELECT p FROM items:s -(IdHasProperty>)- :p
                WHERE s.objKind == "link" LIMIT 25;
  citedLinks = SELECT t FROM items:l -(IdHead>)- :t
               WHERE t.objKind == "link" LIMIT 25;
  peers = SELECT u FROM items:r -(IdPeer>)- :u
          WHERE r.linkMode == "symmetric" LIMIT 25;
  PRINT annotations, citedLinks, peers;
}
"""


def _row(uid, obj):
    # The GSQL loader lacks general CSV quote escaping. Restrict fields to
    # validated IDs, fixed tags and hex. "none" is outside all three alphabets.
    kind = obj["kind"]
    mode = content = value = first = second = "none"
    if kind == "file":
        name, content = obj["label"], obj["hash"]
    elif kind == "link":
        name, first, second = obj["relation"], obj["from"], obj["to"]
        mode = "symmetric" if obj.get("undirected") else "directed"
    elif kind == "property":
        name, first = obj["key"], obj["subject"]
        value = encode(obj["value"]).hex()
    else:
        raise ValueError("unknown TigerGraph object kind")
    fields = (uid, kind, mode, content, name.encode().hex(), value,
              encode(obj).hex(), first, second)
    return (",".join(fields) + "\n").encode("ascii")


def export(collection, path):
    """Write one new private directory of descriptors only and return their count."""
    if not isinstance(path, (str, os.PathLike)):
        raise ValueError("expected a bundle path")
    text = os.fspath(path)
    if not isinstance(text, str) or not text or "\0" in text:
        raise ValueError("expected a non-empty bundle path")
    try:
        encoded = text.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError("expected a UTF-8-encodable bundle path") from None
    if len(encoded) > 4096:
        raise ValueError("expected a bundle path of at most 4096 bytes")
    root = Path(text)
    if not callable(getattr(collection, "objects", None)):
        raise ValueError("expected a collection with objects")
    objects = collection.objects()
    if not isinstance(objects, dict):
        raise ValueError("expected collection objects as a dict")
    inventory(objects)
    try:
        root.mkdir(mode=0o700)
    except OSError:
        # Boundary (#23650): an existing/misshapen bundle path fails
        # closed like every other malformed input, never leaking
        # FileExistsError/FileNotFoundError/NotADirectoryError, and
        # pre-existing content is never touched.
        raise ValueError("expected a new bundle directory") from None
    created = []
    try:
        with (root / "objects.csv").open("xb") as out:
            created.append(root / "objects.csv")
            for uid in sorted(objects):
                row = _row(uid, objects[uid])
                if out.tell() + len(row) > MAX_CSV:
                    raise ValueError("TigerGraph CSV exceeds 32 MiB")
                out.write(row)
        for name, script in (("schema.gsql", SCHEMA), ("queries.gsql", QUERIES)):
            with (root / name).open("xb") as out:
                created.append(root / name)
                out.write(script.encode("ascii"))
    except BaseException:
        for item in created:
            item.unlink(missing_ok=True)
        root.rmdir()
        raise
    return len(objects)
