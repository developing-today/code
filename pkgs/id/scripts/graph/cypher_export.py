"""Offline Neo4j exchange. Only the explicit session adapter performs writes."""
import os
from pathlib import Path

from collection import decode, encode, inventory

MAX_DATA = 32 << 20
SCHEMA = """CREATE CONSTRAINT id_object_key IF NOT EXISTS
FOR (n:IdObject) REQUIRE n.id IS UNIQUE
"""

VERTICES = """UNWIND $rows AS row
MERGE (n:IdObject {id: row.id})
ON CREATE SET n += row
RETURN count(*) AS applied
"""

DIRECTED = """UNWIND $rows AS row
WITH row WHERE row.kind = 'link' AND row.undirected IS NULL
MATCH (a:IdObject {id: row.from}), (b:IdObject {id: row.to})
MERGE (a)-[r:ID_LINK {id: row.id}]->(b)
ON CREATE SET r.relation = row.relation, r.note = row.note
RETURN count(*) AS applied
"""

SHARED = """UNWIND $rows AS row
WITH row WHERE row.kind = 'link' AND row.undirected = true
MATCH (a:IdObject {id: row.from}), (b:IdObject {id: row.to})
MERGE (a)-[r:ID_PEER {id: row.id}]->(b)
ON CREATE SET r.relation = row.relation, r.note = row.note
RETURN count(*) AS applied
"""

PROPERTIES = """UNWIND $rows AS row
WITH row WHERE row.kind = 'property'
MATCH (a:IdObject {id: row.subject}), (p:IdObject {id: row.id})
MERGE (a)-[:ID_PROPERTY]->(p)
RETURN count(*) AS applied
"""

STEPS = {"vertices.cypher": VERTICES, "directed.cypher": DIRECTED,
         "shared.cypher": SHARED, "properties.cypher": PROPERTIES}


def _bundle_path(path):
    if not isinstance(path, (str, os.PathLike)):
        raise ValueError("expected a bundle path")
    text = os.fspath(path)
    if not isinstance(text, str) or not text or "\0" in text:
        raise ValueError("expected a non-empty bundle path")
    try:
        size = len(text.encode("utf-8"))
    except UnicodeEncodeError:
        raise ValueError("expected a non-empty bundle path") from None
    if size > 4096:
        raise ValueError("expected a non-empty bundle path")
    return Path(text)


def export(collection, path):
    """Create a new private bundle. User data never appears in query text."""
    root = _bundle_path(path)
    if not callable(getattr(collection, "objects", None)):
        raise ValueError("expected a collection with objects")
    objects = collection.objects()
    inventory(objects)
    try:
        root.mkdir(mode=0o700)
    except OSError:
        # Boundary (#23650): an existing/misshapen bundle path fails
        # closed like every other malformed input, never leaking
        # FileExistsError/FileNotFoundError/NotADirectoryError, and
        # pre-existing content is never touched.
        raise ValueError("expected a new bundle directory") from None
    written = []
    try:
        with (root / "objects.json").open("xb") as out:
            written.append(root / "objects.json")
            out.write(b"[")
            for i, key in enumerate(sorted(objects)):
                if i:
                    out.write(b",")
                row = encode({"id": key, **objects[key]})
                if out.tell() + len(row) + 1 > MAX_DATA:
                    raise ValueError("Cypher parameters exceed 32 MiB")
                out.write(row)
            out.write(b"]")
        for name, statement in {"schema.cypher": SCHEMA, **STEPS}.items():
            with (root / name).open("xb") as out:
                written.append(root / name)
                out.write(statement.encode("ascii"))
    except BaseException:
        for item in written:
            item.unlink(missing_ok=True)
        root.rmdir()
        raise
    return len(objects)


def read_rows(path):
    """Check a complete snapshot, including IDs and references, before import."""
    with (_bundle_path(path) / "objects.json").open("rb") as src:
        data = src.read(MAX_DATA + 1)
    if len(data) > MAX_DATA:
        raise ValueError("Cypher parameters exceed 32 MiB")
    rows = decode(data)
    if not isinstance(rows, list):
        raise ValueError("expected an array of ID objects")
    objects = {}
    for row in rows:
        if not isinstance(row, dict) or not isinstance(row.get("id"), str):
            raise ValueError("missing object ID")
        key = row["id"]
        if key in objects:
            raise ValueError("duplicate object ID")
        objects[key] = {k: v for k, v in row.items() if k != "id"}
    inventory(objects)
    return rows


def import_bundle(session, path):
    """Explicitly apply to a dedicated Neo4j session. Ignore bundle query files.

    Schema creation is separate. The data phases share one transaction.
    Use a single writer in a fresh database or an existing ID-only projection.
    """
    if not callable(getattr(session, "run", None)) \
            or not callable(getattr(session, "execute_write", None)):
        raise ValueError("expected a session with run/execute_write")
    rows = read_rows(path)
    schema_result = session.run(SCHEMA)
    if not callable(getattr(schema_result, "consume", None)):
        raise ValueError("expected a session result with consume")
    schema_result.consume()

    def apply(tx):
        total = 0
        for statement in STEPS.values():
            for start in range(0, len(rows), 500):
                batch = rows[start:start+500]
                result = tx.run(statement, rows=batch)
                if not callable(getattr(result, "single", None)):
                    raise ValueError("expected a transaction result with single")
                record = result.single(strict=True)
                # A driver Record is mapping-like, not a dict: accept any
                # shape exposing exactly the applied key, refuse the rest.
                try:
                    keys = set(record.keys())
                    count = record["applied"]
                except (AttributeError, TypeError, KeyError, IndexError) as error:
                    raise ValueError("expected an applied count record") from error
                if keys != {"applied"} or type(count) is not int or count < 0:
                    raise ValueError("expected an applied count record")
                total += count
        expected = len(rows) + sum(row["kind"] != "file" for row in rows)
        if total != expected:
            raise ValueError("unexpected projection count")
        return len(rows)

    return session.execute_write(apply)
