"""RFC 6902 JSON Patch with allowlist + atomic rollback (issue #26481).

API-handler template for application/json-patch+json updates:

* operation count limit and pointer depth bound are enforced before
  any operation runs;
* field-level write authorization: every op path (and move/copy
  source) must sit under an allowlisted JSON Pointer prefix,
  compared segment-wise so /admin never matches /administrator;
* the patch applies to a deep copy; any failure — bad op, failed
  test, allowlist violation, or post-patch schema validation errors
  from the caller's validator — leaves the original document
  untouched (atomic rollback) and raises PatchError naming the op.

Refs #21513, #18437, #20785 (batch 21513-b237, cells C313-C315).
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import copy
from collections.abc import Callable

OPERATIONS = ("add", "remove", "replace", "move", "copy", "test")


class PatchError(ValueError):
    """Patch rejected; the original document is unchanged."""

    def __init__(self, message: str, op_index: int | None = None) -> None:
        super().__init__(message)
        self.op_index = op_index


def parse_pointer(pointer: object) -> list[str]:
    """Split an RFC 6901 pointer into unescaped reference tokens."""
    if not isinstance(pointer, str):
        raise PatchError(f"pointer must be a string: {pointer!r}")
    if pointer == "":
        return []
    if not pointer.startswith("/"):
        raise PatchError(f"pointer must be empty or start with '/': {pointer!r}")
    return [
        token.replace("~1", "/").replace("~0", "~") for token in pointer.split("/")[1:]
    ]


def _allowed(tokens: list[str], allowlist: list[list[str]]) -> bool:
    return any(tokens[: len(prefix)] == prefix for prefix in allowlist)


def _json_equal(a: object, b: object) -> bool:
    if isinstance(a, bool) or isinstance(b, bool):
        return type(a) is type(b) and a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return a == b
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(_json_equal(a[k], b[k]) for k in a)  # type: ignore[union-attr]
    if isinstance(a, list):
        return len(a) == len(b) and all(_json_equal(x, y) for x, y in zip(a, b))  # type: ignore[arg-type]
    return a == b


def _parent(doc: object, tokens: list[str], op_index: int) -> tuple[object, str]:
    node = doc
    for token in tokens[:-1]:
        node = _child(node, token, op_index)
    return node, tokens[-1]


def _child(node: object, token: str, op_index: int) -> object:
    if isinstance(node, dict):
        if token not in node:
            raise PatchError(f"no such member {token!r}", op_index)
        return node[token]
    if isinstance(node, list):
        return node[_index(token, len(node), op_index, allow_end=False)]
    raise PatchError(f"cannot descend into {type(node).__name__}", op_index)


def _index(token: str, length: int, op_index: int, allow_end: bool) -> int:
    if token == "-":
        if allow_end:
            return length
        raise PatchError("'-' is only valid as the target of add", op_index)
    if not token.isdigit() or (len(token) > 1 and token.startswith("0")):
        raise PatchError(f"invalid array index {token!r}", op_index)
    index = int(token)
    if index > length or (index == length and not allow_end):
        raise PatchError(f"array index {index} out of bounds (len {length})", op_index)
    return index


def _get(doc: object, tokens: list[str], op_index: int) -> object:
    node = doc
    for token in tokens:
        node = _child(node, token, op_index)
    return node


def _add(doc: object, tokens: list[str], value: object, op_index: int) -> object:
    if not tokens:
        return copy.deepcopy(value)
    parent, token = _parent(doc, tokens, op_index)
    if isinstance(parent, dict):
        parent[token] = copy.deepcopy(value)
    elif isinstance(parent, list):
        parent.insert(
            _index(token, len(parent), op_index, allow_end=True), copy.deepcopy(value)
        )
    else:
        raise PatchError(f"cannot add into {type(parent).__name__}", op_index)
    return doc


def _remove(doc: object, tokens: list[str], op_index: int) -> tuple[object, object]:
    if not tokens:
        raise PatchError("cannot remove the document root", op_index)
    parent, token = _parent(doc, tokens, op_index)
    if isinstance(parent, dict):
        if token not in parent:
            raise PatchError(f"no such member {token!r}", op_index)
        return doc, parent.pop(token)
    if isinstance(parent, list):
        return doc, parent.pop(_index(token, len(parent), op_index, allow_end=False))
    raise PatchError(f"cannot remove from {type(parent).__name__}", op_index)


def apply_patch(
    document: object,
    operations: list[dict],
    *,
    allowlist: list[str] | None = None,
    max_operations: int = 100,
    max_depth: int = 32,
    validate: Callable[[object], list[str]] | None = None,
) -> object:
    """Apply `operations` atomically; return the new document.

    `allowlist` holds JSON Pointer prefixes that may be written (and
    read as move/copy sources); None allows everything, [] allows
    nothing. `validate` runs on the patched document before commit
    and returns schema errors; any error rolls the patch back.
    """
    if not isinstance(operations, list):
        raise PatchError("patch must be a list of operations")
    if len(operations) > max_operations:
        raise PatchError(
            f"patch has {len(operations)} operations, limit is {max_operations}"
        )
    prefixes = None if allowlist is None else [parse_pointer(p) for p in allowlist]

    parsed: list[tuple[str, list[str], list[str] | None, dict]] = []
    for i, op in enumerate(operations):
        if not isinstance(op, dict):
            raise PatchError(f"operation must be an object: {op!r}", i)
        name = op.get("op")
        if name not in OPERATIONS:
            raise PatchError(f"unknown operation {name!r}", i)
        try:
            path = parse_pointer(op.get("path"))
            source = parse_pointer(op.get("from")) if name in ("move", "copy") else None
        except PatchError as exc:
            raise PatchError(str(exc), i) from None
        for tokens in (path, source):
            if tokens is None:
                continue
            if len(tokens) > max_depth:
                raise PatchError(
                    f"pointer depth {len(tokens)} exceeds limit {max_depth}", i
                )
            if prefixes is not None and not _allowed(tokens, prefixes):
                raise PatchError(
                    f"path {'/' + '/'.join(tokens)!r} is not allowlisted", i
                )
        if (
            name == "move"
            and source is not None
            and path[: len(source)] == source
            and len(path) > len(source)
        ):
            raise PatchError("cannot move a value into its own child", i)
        parsed.append((name, path, source, op))

    result = copy.deepcopy(document)
    for i, (name, path, source, op) in enumerate(parsed):
        if name == "add":
            if "value" not in op:
                raise PatchError("add requires a value", i)
            result = _add(result, path, op["value"], i)
        elif name == "remove":
            result, _ = _remove(result, path, i)
        elif name == "replace":
            if "value" not in op:
                raise PatchError("replace requires a value", i)
            _get(result, path, i)  # target must exist
            result, _ = _remove(result, path, i) if path else (result, None)
            result = _add(result, path, op["value"], i)
        elif name == "move":
            assert source is not None
            result, value = _remove(result, source, i)
            result = _add(result, path, value, i)
        elif name == "copy":
            assert source is not None
            result = _add(result, path, _get(result, source, i), i)
        elif name == "test":
            if "value" not in op:
                raise PatchError("test requires a value", i)
            if not _json_equal(_get(result, path, i), op["value"]):
                raise PatchError(f"test failed at {op.get('path')!r}", i)
    if validate is not None:
        errors = validate(result)
        if errors:
            raise PatchError("post-patch validation failed: " + "; ".join(errors))
    return result
