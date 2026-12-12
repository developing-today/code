"""Read-only, single-hop property graph over indexed immutable descriptors."""

from functools import lru_cache

from collection import decode, digest, encode, validate

# Structural fields are never shadowed by user-defined assertions.
STRUCTURAL = frozenset({
    "id", "kind", "label", "format", "hash", "size", "sources",
    "from", "relation", "to", "note", "undirected", "subject", "key", "value",
})


class _Reader:
    def __init__(self, collection):
        db = getattr(collection, "db", None)
        if db is None or not callable(getattr(db, "execute", None)):
            raise ValueError("expected a collection with a database")
        self.db = db
        self.remaining = 100000
        self.bytes = 64 << 20

    def read(self, row):
        self.remaining -= 1
        if self.remaining < 0:
            raise ValueError("graph read exceeds 100000 descriptor visits")
        if row is None:
            raise ValueError("unknown object")
        key, raw = row
        self.bytes -= len(raw)
        if self.bytes < 0:
            raise ValueError("graph read exceeds 64 MiB")
        obj = decode(raw)
        if validate(obj) != key:
            raise ValueError("descriptor digest mismatch")
        return obj

    def get(self, key):
        return self.read(self.db.execute(
            "SELECT id,descriptor FROM objects WHERE id=?", (key,)).fetchone())

    def properties(self, subject, name=None):
        sql = """SELECT id,descriptor FROM objects
                 WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
                   AND json_extract(CAST(descriptor AS TEXT), '$.subject')=?"""
        params = [subject]
        if name is not None and "\0" not in name:
            sql += " AND json_extract(CAST(descriptor AS TEXT), '$.key')=?"
            params.append(name)
        for row in self.db.execute(sql, params):
            prop = self.read(row)
            # Some SQLite versions trim JSON strings at an embedded NUL.
            if name is None or prop["key"] == name:
                yield {"id": row[0], **prop}


def show(collection, key):
    """One ID, its structural fields and all direct assertions with their IDs."""
    digest(key)
    reader = _Reader(collection)
    result = {"id": key, **reader.get(key)}
    result["properties"] = sorted(reader.properties(key), key=lambda p: (p["key"], p["id"]))
    return result


def candidates(pattern, reverse):
    """Only structural keys vary the fixed SQL. Every user value is bound."""
    _validate_pattern(pattern)
    if type(reverse) is not bool:
        raise ValueError("reverse must be a boolean")
    sql = """SELECT id,descriptor FROM objects
             WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'"""
    params = []
    source, target = ((pattern.right, pattern.left) if reverse else (pattern.left, pattern.right))
    columns = {
        source: "json_extract(CAST(descriptor AS TEXT), '$.from')",
        target: "json_extract(CAST(descriptor AS TEXT), '$.to')",
        pattern.edge: "id",
    }
    for name, field, value in pattern.filters:
        if field == "id":
            sql += " AND " + columns[name] + "=?"
            params.append(value)
    if pattern.relation is not None and "\0" not in pattern.relation:
        sql += " AND json_extract(CAST(descriptor AS TEXT), '$.relation')=?"
        params.append(pattern.relation)
    return sql, params


def _validate_pattern(pattern):
    """Re-check parse()'s invariants for directly constructed Patterns (#23344).

    Pattern is a public dataclass; without this, limit=0/negative never
    trips the ``len(rows) == pattern.limit`` stop (unbounded match),
    limit>1000 exceeds the documented bound, and an unknown direction
    silently widens to either-orientation matching.
    """
    if not all(hasattr(pattern, field) for field in (
            "left", "edge", "right", "relation", "direction",
            "filters", "returns", "limit")):
        raise ValueError("expected a MATCH pattern")
    if isinstance(pattern.limit, bool) or not isinstance(pattern.limit, int) \
            or not 1 <= pattern.limit <= 1000:
        raise ValueError("expected LIMIT between 1 and 1000")
    if pattern.direction not in ("out", "in", "either", "undirected"):
        raise ValueError(f"unknown MATCH direction: {pattern.direction!r}")
    def within(value, limit):
        # Surrogate text refuses like any oversized name (#23564), never
        # leaking UnicodeEncodeError from the byte-length check.
        try:
            return len(value.encode()) <= limit
        except UnicodeEncodeError:
            return False

    def name(value):
        # Exact spelling (#23666), mirroring parse(): no padded or
        # control-character lookalike identifiers in direct Patterns.
        return isinstance(value, str) and value == value.strip() and value \
            and value.isprintable() and within(value, 128)

    variables = [pattern.left, pattern.edge, pattern.right]
    if not all(name(v) for v in variables) or len(set(variables)) != 3:
        raise ValueError("expected three distinct variables")
    if pattern.relation is not None and not name(pattern.relation):
        raise ValueError("expected a relation name of at most 128 bytes")
    if not isinstance(pattern.filters, (list, tuple)):
        raise ValueError("expected a list of filters")
    if len(pattern.filters) > 16:
        raise ValueError("at most 16 filters")
    if not isinstance(pattern.returns, (list, tuple)):
        raise ValueError("expected a list of return fields")
    if not 1 <= len(pattern.returns) <= 32:
        raise ValueError("expected 1 to 32 return fields")
    bound = set(variables)
    for entry in pattern.filters:
        if not isinstance(entry, (list, tuple)) or len(entry) != 3:
            raise ValueError("expected (variable, field, value) filters")
        var, field, value = entry
        if not isinstance(var, str) or var not in bound:
            raise ValueError("unbound variable in filter")
        if not name(field):
            raise ValueError("expected a filter field of at most 128 bytes")
        if not (type(value) is bool
                or (type(value) is int and abs(value) <= 2**53 - 1)
                or (isinstance(value, str) and within(value, 4096))):
            raise ValueError(
                "expected boolean, safe integer or string up to 4096 bytes")
    seen = set()
    for entry in pattern.returns:
        if not isinstance(entry, (list, tuple)) or len(entry) != 2:
            raise ValueError("expected (variable, field) return fields")
        var, field = entry
        if not isinstance(var, str) or var not in bound:
            raise ValueError("unbound variable in return")
        if not name(field):
            raise ValueError("expected a return field of at most 128 bytes")
        if f"{var}.{field}" in seen:
            raise ValueError("duplicate return field")
        seen.add(f"{var}.{field}")


def match(collection, pattern):
    """Bind rows in each permitted orientation. Keep parallel IDs distinct."""
    _validate_pattern(pattern)
    reader = _Reader(collection)
    get = lru_cache(maxsize=256)(reader.get)

    def field(key, name):
        if name == "id":
            return key
        if name in STRUCTURAL:
            obj = get(key)
            if name == "undirected" and obj["kind"] == "link":
                return obj.get(name, False)
            return obj.get(name)
        values = [p["value"] for p in reader.properties(key, name.removeprefix("prop:"))]
        if not values:
            return None
        return values[0] if len(values) == 1 else sorted(values, key=encode)

    def equal(actual, expected):
        options = actual if isinstance(actual, list) else [actual]
        return any(type(v) is type(expected) and v == expected for v in options)

    rows = []
    remaining = 8 << 20
    orientations = {"in": [True], "out": [False]}.get(pattern.direction, [False, True])
    for reverse in orientations:
        for row in reader.db.execute(*candidates(pattern, reverse)):
            edge = reader.read(row)
            if pattern.relation is not None and edge["relation"] != pattern.relation:
                continue
            symmetric = edge.get("undirected", False)
            if (pattern.direction == "undirected" and not symmetric
                    or pattern.direction in ("out", "in") and symmetric):
                continue
            left, right = edge["from"], edge["to"]
            if reverse:
                if left == right and len(orientations) == 2:
                    continue
                left, right = right, left
            ids = {pattern.left: left, pattern.edge: row[0], pattern.right: right}
            if not all(equal(field(ids[var], name), value)
                       for var, name, value in pattern.filters):
                continue
            result = {}
            for var, name in pattern.returns:
                value = field(ids[var], name)
                remaining -= len(encode(value)) + len(encode(f"{var}.{name}")) + 4
                if remaining < 0:
                    raise ValueError("MATCH output exceeds 8 MiB")
                result[f"{var}.{name}"] = value
            rows.append(result)
            if len(rows) == pattern.limit:
                return rows
    return rows
