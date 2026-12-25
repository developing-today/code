#!/usr/bin/env python3
"""Bidirectional schema lens core (#22021, IDEA-0636).

Cambria-lineage pure lens engine: rename, add, remove, hoist, plunge,
wrap/unwrap and convert over plain dict documents, addressed by a
content hash of the canonical op list, so v2 peers can read and
co-edit v1 objects without mutating historical bytes. Graph
registration and signing stay with the umbrella.

Ops are dicts: {"op": "rename", "from": a, "to": b},
{"op": "add", "field": f, "default": v},
{"op": "remove", "field": f, "default": v} (inverse re-adds the
default — values differing from it are not recoverable, by design),
{"op": "hoist", "parent": p, "field": f} / {"op": "plunge", ...},
{"op": "wrap", "field": f, "wrapper": w} / {"op": "unwrap", ...},
{"op": "convert", "field": f, "to": "str"|"int"}.
"""

import copy
import hashlib
import json

_OPS = ("rename", "add", "remove", "hoist", "plunge", "wrap", "unwrap", "convert")
MAX_OPS = 64


def lens_hash(ops):
    """Content address of a lens: sha256 over canonical op JSON."""
    _validate(ops)
    payload = json.dumps(ops, sort_keys=True, separators=(",", ":"))
    return "sha256:" + hashlib.sha256(payload.encode()).hexdigest()


def _validate(ops):
    if len(ops) > MAX_OPS:
        raise ValueError(f"lens exceeds {MAX_OPS} ops")
    for op in ops:
        if op.get("op") not in _OPS:
            raise ValueError(f"unknown lens op {op.get('op')!r}")


def _require(doc, field):
    if field not in doc:
        raise ValueError(f"field {field!r} missing")
    return doc[field]


def _absent(doc, field):
    if field in doc:
        raise ValueError(f"field {field!r} already present (collision)")


def _apply_one(doc, op):
    kind = op["op"]
    if kind == "rename":
        _absent(doc, op["to"])
        doc[op["to"]] = (
            doc.pop(op["from"]) if op["from"] in doc else _require(doc, op["from"])
        )
    elif kind == "add":
        _absent(doc, op["field"])
        doc[op["field"]] = copy.deepcopy(op.get("default"))
    elif kind == "remove":
        _require(doc, op["field"])
        del doc[op["field"]]
    elif kind == "hoist":
        parent = _require(doc, op["parent"])
        if not isinstance(parent, dict):
            raise ValueError(f"parent {op['parent']!r} is not an object")
        _absent(doc, op["field"])
        doc[op["field"]] = (
            parent.pop(op["field"])
            if op["field"] in parent
            else _require(parent, op["field"])
        )
        if not parent:
            del doc[op["parent"]]
    elif kind == "plunge":
        value = _require(doc, op["field"])
        parent = doc.setdefault(op["parent"], {})
        if not isinstance(parent, dict):
            raise ValueError(f"parent {op['parent']!r} is not an object")
        _absent(parent, op["field"])
        parent[op["field"]] = value
        del doc[op["field"]]
    elif kind == "wrap":
        doc[op["field"]] = {op["wrapper"]: _require(doc, op["field"])}
    elif kind == "unwrap":
        value = _require(doc, op["field"])
        if not isinstance(value, dict) or set(value) != {op["wrapper"]}:
            raise ValueError("unwrap refuses wrappers with extra/missing members")
        doc[op["field"]] = value[op["wrapper"]]
    elif kind == "convert":
        value = _require(doc, op["field"])
        if op["to"] == "str":
            if isinstance(value, bool) or not isinstance(value, int):
                raise ValueError("convert to str needs an int")
            doc[op["field"]] = str(value)
        elif op["to"] == "int":
            if not isinstance(value, str) or not value.lstrip("-").isdigit():
                raise ValueError("convert to int needs a decimal string")
            doc[op["field"]] = int(value)
        else:
            raise ValueError(f"unknown convert target {op['to']!r}")
    return doc


def apply_lens(document, ops):
    """New document with the lens applied; the input (historical
    bytes) is never mutated."""
    _validate(ops)
    doc = copy.deepcopy(document)
    for op in ops:
        _apply_one(doc, op)
    return doc


def invert_ops(ops):
    """Inverse lens: reversed order, each op flipped. add<->remove
    carry the same default; convert flips its target."""
    _validate(ops)
    inverse = []
    for op in reversed(ops):
        kind = op["op"]
        if kind == "rename":
            inverse.append({"op": "rename", "from": op["to"], "to": op["from"]})
        elif kind == "add":
            inverse.append(
                {
                    "op": "remove",
                    "field": op["field"],
                    "default": copy.deepcopy(op.get("default")),
                }
            )
        elif kind == "remove":
            inverse.append(
                {
                    "op": "add",
                    "field": op["field"],
                    "default": copy.deepcopy(op.get("default")),
                }
            )
        elif kind == "hoist":
            inverse.append(
                {"op": "plunge", "parent": op["parent"], "field": op["field"]}
            )
        elif kind == "plunge":
            inverse.append(
                {"op": "hoist", "parent": op["parent"], "field": op["field"]}
            )
        elif kind == "wrap":
            inverse.append(
                {"op": "unwrap", "field": op["field"], "wrapper": op["wrapper"]}
            )
        elif kind == "unwrap":
            inverse.append(
                {"op": "wrap", "field": op["field"], "wrapper": op["wrapper"]}
            )
        elif kind == "convert":
            inverse.append(
                {
                    "op": "convert",
                    "field": op["field"],
                    "to": "int" if op["to"] == "str" else "str",
                }
            )
    return inverse


if __name__ == "__main__":
    ops = [
        {"op": "rename", "from": "name", "to": "title"},
        {"op": "add", "field": "tags", "default": []},
    ]
    doc = {"name": "x"}
    assert apply_lens(apply_lens(doc, ops), invert_ops(ops)) == doc
    assert lens_hash(ops).startswith("sha256:")
    print("schema_lens: ok")
