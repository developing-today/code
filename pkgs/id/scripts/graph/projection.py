"""RDF is a derived view. Only the native verifier can produce signed assertions."""
import hashlib
import json
import os
import re
import subprocess
from urllib.parse import quote

from pyoxigraph import Literal, NamedNode, Quad, Store

from atlas_graph import validate_hits
from collection import MAX_INLINE, decode, inventory, label, validate

NS = "urn:id:"
PREFIXES = {"id": NS, "rel": NS + "relation:", "field": NS + "field:", "prop": NS + "property:"}


def node(name):
    return NamedNode(NS + name)


def native_term(term):
    if term["kind"] == "typed":
        return node(f'typed:{term["tag"]}:{term["hex"]}')
    prefix = "envelope:" if term["kind"] == "envelope" else ""
    return node(prefix + term["id"])


def assertions(add, raw, content, verifier):
    result = subprocess.run([verifier], input=raw, capture_output=True, check=True, timeout=10)
    record = decode(result.stdout)
    if record["schema"] != "id.graph-export/v1" or record["record"] != content:
        raise ValueError("native projection identity mismatch")
    envelope = node("envelope:" + content)
    add(envelope, "content", node(content))
    add(envelope, "graph", node("graph:" + record["graph"]))
    add(envelope, "key", Literal(record["key"]))
    add(envelope, "signer", Literal(record["signer"]))
    add(envelope, "context", Literal(record["context"]))
    if record["source_record"]:
        add(envelope, "sourceRecord", node("envelope:" + record["source_record"]))
    for i, terms in enumerate(record["triples"]):
        assertion = node(f"assertion:{content}:{i}")
        add(envelope, "assertion", assertion)
        add(assertion, "index", Literal(i))
        for role, term in zip(("subject", "predicate", "object"), terms, strict=True):
            add(assertion, role, native_term(term))


def fields(add, root, data):
    # Child addresses use an unambiguous path of encoded field names or indices.
    # Never interpret JSON as RDF contexts, network locations or signed evidence.
    count = 0

    def visit(parent, value, depth):
        nonlocal count
        count += 1
        if depth > 32 or count > 10000:
            raise ValueError("JSON projection too deep or wide")
        if isinstance(value, (dict, list)):
            is_list = isinstance(value, list)
            add(parent, "kind", Literal("array" if is_list else "object"))
            pairs = enumerate(value) if is_list else value.items()
            for key, child in pairs:
                edge = "index:" + str(key) if is_list else "field:" + quote(key, safe="")
                if len(edge) > 2048:
                    raise ValueError("JSON field too long")
                address = hashlib.sha256((parent.value + "/" + edge).encode()).hexdigest()
                target = node("json:" + address)
                add(parent, edge, target)
                if is_list:
                    add(target, "index", Literal(key))
                visit(target, child, depth + 1)
        else:
            # Preserve JSON type, including null versus the string "null".
            add(parent, "json", Literal(json.dumps(value, ensure_ascii=False, allow_nan=False)))
            if isinstance(value, str):
                add(parent, "text", Literal(value))

    visit(root, data, 0)


def _require_collection(collection):
    if not all(callable(getattr(collection, m, None))
               for m in ("objects", "placement", "read")):
        raise ValueError("expected a collection with objects/placement/read")


def project(collection, *, verifier=None, expand=False):
    _require_collection(collection)
    if type(expand) is not bool:
        raise ValueError("expand must be a boolean")
    if verifier is not None:
        if not isinstance(verifier, (str, os.PathLike)) \
                or not isinstance(os.fspath(verifier), str) \
                or not os.fspath(verifier) or "\0" in os.fspath(verifier):
            raise ValueError("expected a non-empty verifier path")
        verifier = os.fspath(verifier)
    objects = collection.objects()
    inventory(objects)
    store = Store()
    seen = set()
    budget = 100000

    def add(subject, predicate, target):
        nonlocal budget
        budget -= 1
        if budget < 0:
            raise ValueError("projection exceeds 100000 triples")
        store.add(Quad(subject, node(predicate), target))

    for key, obj in objects.items():
        subject = node(key)
        add(subject, "kind", Literal(obj["kind"]))
        if obj["kind"] == "property":
            owner = node(obj["subject"])
            predicate = "property:" + quote(obj["key"], safe="")
            literal = Literal(obj["value"])
            add(owner, predicate, literal)
            add(owner, "property", subject)
            add(subject, "subject", owner)
            add(subject, "predicate", node(predicate))
            add(subject, "object", literal)
            continue
        if obj["kind"] == "link":
            origin, target = node(obj["from"]), node(obj["to"])
            relation = "relation:" + quote(obj["relation"], safe="")
            add(origin, relation, target)
            symmetric = obj.get("undirected", False)
            add(subject, "undirected", Literal(symmetric))
            if symmetric and origin != target:
                add(target, relation, origin)
            add(subject, "subject", origin)
            add(subject, "predicate", node(relation))
            add(subject, "object", target)
            if obj["note"]:
                add(subject, "note", Literal(obj["note"]))
            continue
        content = obj["hash"]
        add(subject, "content", node(content))
        add(subject, "label", Literal(obj["label"]))
        add(subject, "format", Literal(obj["format"]))
        add(node(content), "bytes", Literal(obj["size"]))
        for source in obj["sources"]:
            add(subject, "source", Literal(source))
        fmt = obj["format"]
        if (content, fmt) in seen or collection.placement(content) == "missing":
            continue
        seen.add((content, fmt))
        if fmt == "json" and expand:
            root = node("json:" + content)
            add(node(content), "document", root)
            fields(add, root, decode(collection.read(obj)))
        elif fmt == "record" and verifier:
            assertions(add, collection.read(obj), content, verifier)
    return store


def query(store, sparql):
    # Conservative local-only profile. Refuse escapes that might hide a keyword.
    if not isinstance(sparql, str):
        raise ValueError("expected a SPARQL string")
    if len(sparql.encode()) > 65536 or re.search(r"service|\\[uU]", sparql, re.I):
        raise ValueError("federation and Unicode escapes disabled")
    return store.query(sparql, prefixes=PREFIXES)


def _assertions_for_search(collection, key):
    # Reuse the partial property index. It is subject-first, so searching
    # by key still scans assertions, but avoids decoding every link and file.
    db = getattr(collection, "db", None)
    if not callable(getattr(db, "execute", None)):
        raise ValueError("expected a collection with a database")
    sql = """SELECT id,descriptor FROM objects INDEXED BY graph_subject
             WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'"""
    params = []
    if "\0" not in key:
        sql += " AND json_extract(CAST(descriptor AS TEXT), '$.key')=?"
        params.append(key)
    for identifier, raw in db.execute(sql, params):
        assertion = decode(raw)
        if validate(assertion) != identifier:
            raise ValueError("descriptor digest mismatch")
        # SQLite versions differ on JSON strings containing embedded NUL.
        if assertion["key"] == key:
            yield identifier, assertion


def searchable(collection, *, property_key=None):
    _require_collection(collection)
    if property_key is not None:
        label(property_key, 128, exact=True)
        entries = _assertions_for_search(collection, property_key)
    else:
        entries = collection.objects().items()
    docs = {}
    total = 0
    for key, obj in entries:
        if obj["kind"] == "link":
            text = obj["note"] or obj["relation"]
        elif obj["kind"] == "property":
            text = obj["key"] + " " + json.dumps(obj["value"], ensure_ascii=False)
        elif (obj["format"] in ("text", "json") and obj["size"] <= MAX_INLINE
              and collection.placement(obj["hash"]) != "missing"):
            text = collection.read(obj).decode("utf-8")
            if obj["format"] == "json":
                parsed = decode(text.encode())
                if isinstance(parsed, dict) and parsed.get("format") == "id.atlas-note.v1":
                    text = parsed.get("text")
                    if not isinstance(text, str):
                        raise ValueError("malformed note")
        else:
            text = obj["label"]
        total += len(text.encode())
        if total > 32 << 20 or len(docs) >= 10000:
            raise ValueError("search scope too large")
        docs[key] = text
    return docs


def add_hits(store, hits):
    """Query-local numeric ranks. Never persist the query, ranks or embeddings."""
    validate_hits(hits)
    for hit in hits:
        subject = node(hit["id"])
        for key, name in (("lexical_rank", "lexicalRank"), ("vector_rank", "vectorRank"),
                          ("score", "score")):
            if hit[key] is not None:
                store.add(Quad(subject, node(name), Literal(hit[key])))
