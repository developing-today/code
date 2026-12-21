"""Read-only, bounded property graph over indexed immutable descriptors."""

from functools import lru_cache

from atlas_graph import validate_hits
from collection import decode, digest, encode, label, validate
from match_syntax import MAX_HOPS, Pattern, Step

# Structural fields are never shadowed by user-defined assertions.
STRUCTURAL = frozenset({
    "id", "kind", "label", "format", "hash", "size", "sources",
    "from", "relation", "to", "note", "undirected", "subject", "key", "value",
})


MAX_VISITS = 100000
MAX_LOOKUPS = 100000
MAX_OUTPUT = 8 << 20


class DescriptorReader:
    def __init__(self, collection):
        db = getattr(collection, "db", None)
        if db is None or not callable(getattr(db, "execute", None)):
            raise ValueError("expected a collection with a database")
        self.db = db
        self.remaining = MAX_VISITS
        self.lookups = MAX_LOOKUPS
        self.bytes = 64 << 20

    def execute(self, sql, params):
        # A lookup with no rows still costs work, especially at the end of a path.
        self.lookups -= 1
        if self.lookups < 0:
            raise ValueError("graph read exceeds 100000 index lookups")
        return self.db.execute(sql, params)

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
        return self.read(self.execute(
            "SELECT id,descriptor FROM objects WHERE id=?", (key,)).fetchone())

    def aliases(self, key):
        sql = """SELECT id,descriptor FROM objects
                 WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
                   AND json_extract(CAST(descriptor AS TEXT), '$.hash')=?"""
        for row in self.execute(sql, [key]):
            yield row[0], self.read(row)

    def properties(self, subject, name=None):
        sql = """SELECT id,descriptor FROM objects
                 WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
                   AND json_extract(CAST(descriptor AS TEXT), '$.subject')=?"""
        params = [subject]
        if name is not None and "\0" not in name:
            sql += " AND json_extract(CAST(descriptor AS TEXT), '$.key')=?"
            params.append(name)
        for row in self.execute(sql, params):
            prop = self.read(row)
            # Some SQLite versions trim JSON strings at an embedded NUL.
            if name is None or prop["key"] == name:
                yield {"id": row[0], **prop}


def show(collection, key):
    """One ID, its structural fields and all direct assertions with their IDs."""
    digest(key)
    reader = DescriptorReader(collection)
    result = {"id": key, **reader.get(key)}
    result["properties"] = sorted(reader.properties(key), key=lambda p: (p["key"], p["id"]))
    return result


def _validate_pattern(pattern):
    """Re-check parse()'s invariants for directly constructed Patterns (#23344).

    Pattern is a public dataclass; without this, limit=0/negative never
    trips the ``len(rows) == pattern.limit`` stop (unbounded match),
    limit>1000 exceeds the documented bound, and an unknown direction
    silently widens to either-orientation matching.
    """
    if not isinstance(pattern, Pattern) or not isinstance(pattern.steps, tuple) \
            or len(pattern.steps) >= MAX_HOPS:
        raise ValueError("expected a MATCH pattern with one to six hops")
    if isinstance(pattern.limit, bool) or not isinstance(pattern.limit, int) \
            or not 1 <= pattern.limit <= 1000:
        raise ValueError("expected LIMIT between 1 and 1000")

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

    bound = set()
    for step in pattern.hops:
        if not isinstance(step, Step):
            raise ValueError("expected a MATCH step")
        variables = (step.left, step.edge, step.right)
        if not all(name(v) for v in variables) or len(set(variables)) != 3:
            raise ValueError("expected three distinct variables per hop")
        if step.direction not in ("out", "in", "either", "undirected"):
            raise ValueError("unknown MATCH direction")
        if step.relation is not None and not name(step.relation):
            raise ValueError("expected a relation name of at most 128 bytes")
        if step.edge in bound or (bound and not bound.intersection(variables)):
            raise ValueError("expected connected hops with fresh relationship variables")
        bound.update(variables)
    if not isinstance(pattern.filters, (list, tuple)):
        raise ValueError("expected a list of filters")
    if len(pattern.filters) > 16:
        raise ValueError("at most 16 filters")
    if not isinstance(pattern.returns, (list, tuple)):
        raise ValueError("expected a list of return fields")
    if not 1 <= len(pattern.returns) <= 32:
        raise ValueError("expected 1 to 32 return fields")
    equalities = {}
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
        if (var, field) in equalities and equalities[var, field] != (type(value), value):
            raise ValueError("contradictory filter field")
        equalities[var, field] = type(value), value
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
    return bound


def validate_search(pattern, seed, via_property=None):
    if not isinstance(seed, str) or seed not in _validate_pattern(pattern):
        raise ValueError("expected a search variable in this MATCH pattern")
    if via_property is not None:
        label(via_property, 128, exact=True)


def _fixed(pattern):
    return {var: value for var, field, value in pattern.filters if field == "id"}


def _variables(step):
    return step.left, step.edge, step.right


def _plan(pattern, seed):
    """Prefer edge identity, then bound endpoints and exact relations.

    After the first hop every step must touch an already visited variable.
    An ID filter alone must never turn a later hop into a Cartesian product.
    """
    fixed = set(_fixed(pattern))
    if seed is not None:
        fixed.add(seed)
    reached = set()
    pending = list(pattern.hops)
    while pending:
        known = fixed | reached

        def priority(step):
            return (step.edge in known,
                    int(step.left in known) + int(step.right in known),
                    step.relation is not None)

        eligible = (s for s in pending if not reached or reached.intersection(_variables(s)))
        step = max(eligible, key=priority)
        pending.remove(step)
        yield step, known
        reached.update(_variables(step))


def _orientations(step):
    return {"in": (True,), "out": (False,)}.get(step.direction, (False, True))


def _statement(step, reverse, ids):
    """Only structural keys vary the fixed SQL. Every user value is bound."""
    sql = """SELECT id,descriptor FROM objects
             WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'"""
    params = []
    source, target = ((step.right, step.left) if reverse else (step.left, step.right))
    columns = {
        step.edge: "id",
        source: "json_extract(CAST(descriptor AS TEXT), '$.from')",
        target: "json_extract(CAST(descriptor AS TEXT), '$.to')",
    }
    for var, column in columns.items():
        if var in ids:
            sql += " AND " + column + "=?"
            params.append(ids[var])
    if step.relation is not None:
        sql += " AND json_extract(CAST(descriptor AS TEXT), '$.relation')=?"
        params.append(step.relation)
    return sql, params


def candidates(pattern, reverse):
    """Preserve the single-hop SQL inspection API."""
    _validate_pattern(pattern)
    if type(reverse) is not bool:
        raise ValueError("reverse must be a boolean")
    if pattern.steps:
        raise ValueError("use explain for paths")
    return _statement(pattern.hops[0], reverse, _fixed(pattern))


def explain(collection, pattern, *, seed=None):
    """Return the ordered joins and SQLite access plans without accessing payloads."""
    _validate_pattern(pattern)
    if seed is not None:
        validate_search(pattern, seed)
    reader = DescriptorReader(collection)
    result = []
    for step, known in _plan(pattern, seed):
        variables = _variables(step)
        bindings = {v: "?" for v in variables if v in known}
        plans = []
        for reverse in _orientations(step):
            sql, values = _statement(step, reverse, bindings)
            detail = [row[3] for row in reader.execute("EXPLAIN QUERY PLAN " + sql, values)]
            plans.append({"reverse": reverse, "detail": detail})
        result.append({"edge": step.edge, "bound": list(bindings), "plans": plans})
    return result


def _expand(reader, step, ids, used):
    for reverse in _orientations(step):
        for row in reader.execute(*_statement(step, reverse, ids)):
            edge_id = row[0]
            edge = reader.read(row)
            if edge_id in used or (step.relation is not None and edge["relation"] != step.relation):
                continue
            symmetric = edge.get("undirected", False)
            if (step.direction == "undirected" and not symmetric
                    or step.direction in ("out", "in") and symmetric):
                continue
            left, right = edge["from"], edge["to"]
            if reverse:
                if left == right and step.direction != "in":
                    continue
                left, right = right, left
            binding = {step.left: left, step.edge: edge_id, step.right: right}
            if all(ids.get(var, key) == key for var, key in binding.items()):
                yield binding


def _starts(reader, fixed, seed, hits, via_property):
    if hits is None:
        yield fixed, None
        return
    for hit in hits:
        key = hit["id"]
        if via_property is not None:
            prop = reader.get(key)
            if prop["kind"] != "property" or prop["key"] != via_property:
                continue
            key = prop["subject"]
        if fixed.get(seed, key) == key:
            yield fixed | {seed: key}, {**hit, "variable": seed, "bound_id": key}


def match(collection, pattern, *, seed=None, hits=None, via_property=None):
    """Stream a bounded depth-first join with one read and row budget across seeds."""
    _validate_pattern(pattern)
    if hits is not None:
        validate_search(pattern, seed, via_property)
        validate_hits(hits)
        for hit in hits:
            digest(hit["id"])
    elif seed is not None or via_property is not None:
        raise ValueError("expected ranked search hits")
    reader = DescriptorReader(collection)
    get = lru_cache(maxsize=256)(reader.get)

    @lru_cache(maxsize=512)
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

    steps = []
    checked = set()
    for step, _ in _plan(pattern, seed):
        # Test each filter as soon as its object has actually been visited.
        names = set(_variables(step)) - checked
        filters = [(v, k, x) for v, k, x in pattern.filters if v in names and k != "id"]
        steps.append((step, filters))
        checked.update(names)

    def walk(depth, ids, used):
        if depth == len(steps):
            yield ids
            return
        step, filters = steps[depth]
        for binding in _expand(reader, step, ids, used):
            if all(equal(field(binding[v], k), x) for v, k, x in filters):
                yield from walk(depth + 1, ids | binding, used | {binding[step.edge]})

    rows = []
    remaining = MAX_OUTPUT - 2
    for start, evidence in _starts(reader, _fixed(pattern), seed, hits, via_property):
        for ids in walk(0, start, set()):
            result = {} if evidence is None else {"@search": evidence}
            remaining -= len(encode(result)) + 1
            for var, name in pattern.returns:
                value = field(ids[var], name)
                remaining -= len(encode(value)) + len(encode(f"{var}.{name}")) + 2
                if remaining < 0:
                    raise ValueError("MATCH output exceeds 8 MiB")
                result[f"{var}.{name}"] = value
            rows.append(result)
            if len(rows) == pattern.limit:
                return rows
    return rows
