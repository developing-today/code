"""Exact name routing from local preferences. No network, imports or peer claims."""

import re
from datetime import date, datetime, timezone

_OWNER = re.compile(r"[0-9a-f]{64}")
_OBJECT = re.compile(r"content/raw-blake3-256\.[0-9a-f]{64}")
_EPOCH = date(1970, 1, 1)


def _require(ok: bool) -> None:
    if not ok:
        raise ValueError("invalid local namespace policy or lookup")


def _label(value) -> None:
    # Exact spelling (#23646): padded labels are lookalike keys distinct
    # from the unpadded name, so refuse leading/trailing whitespace.
    _require(isinstance(value, str) and value == value.strip() and value
             and 1 <= len(value) <= 256 and value.isprintable())


def validate_policy(policy) -> None:
    _require(isinstance(policy, dict) and len(policy) <= 1024)
    for owner, layers in policy.items():
        _require(isinstance(owner, str) and _OWNER.fullmatch(owner) is not None)
        _require(isinstance(layers, list) and len(layers) <= 64)
        seen = set()
        for layer in layers:
            _require(isinstance(layer, dict) and layer.keys() == {"layer", "bindings"})
            _label(layer["layer"])
            _require(layer["layer"] not in seen)
            seen.add(layer["layer"])
            _require(isinstance(layer["bindings"], dict) and len(layer["bindings"]) <= 4096)
            for name, target in layer["bindings"].items():
                _label(name)
                if isinstance(target, dict):
                    _require(target.keys() == {"app", "ids"} and target["app"] == "daily")
                    ids = target["ids"]
                    _require(isinstance(ids, list) and 1 <= len(ids) <= 4096
                             and all(isinstance(item, str) for item in ids)
                             and len(set(ids)) == len(ids))
                else:
                    ids = [target]
                for item in ids:
                    _require(isinstance(item, str) and _OBJECT.fullmatch(item) is not None)


def resolve(
    policy: dict, owner: str, name: str, visible: set[str], *, day: date | None = None
) -> str | None:
    """Try this owner's ordered layers only on exact misses. Hidden hits stop lookup."""
    _require(isinstance(owner, str) and _OWNER.fullmatch(owner) is not None)
    _label(name)
    _require(isinstance(visible, (set, frozenset)) and len(visible) <= 10000
             and all(isinstance(item, str) and _OBJECT.fullmatch(item) is not None
                     for item in visible))
    _require(day is None or type(day) is date)
    validate_policy(policy)
    for layer in policy.get(owner, []):
        if name not in layer["bindings"]:
            continue
        target = layer["bindings"][name]
        if isinstance(target, dict):
            ids = target["ids"]
            today = day if day is not None else datetime.now(timezone.utc).date()
            target = ids[(today - _EPOCH).days % len(ids)]
        return target if target in visible else None
    return None
