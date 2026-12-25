"""Cargo SemVer requirement expansion checks (issue #27145).

Implements Cargo's caret (left-most non-zero) and tilde requirement
semantics as interval expansion, plus strict separation of the three
dependency tables. Oracle: The Cargo Book, "Specifying Dependencies"
(caret: ^1.2.3 := >=1.2.3 <2.0.0, ^0.2.3 := >=0.2.3 <0.3.0,
^0.0.3 := >=0.0.3 <0.0.4; tilde: ~1.2.3 := >=1.2.3 <1.3.0,
~1.2 := >=1.2.0 <1.3.0, ~1 := >=1.0.0 <2.0.0). A bare version is a
caret requirement. Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import re

_VERSION = re.compile(r"^(\d+)(?:\.(\d+))?(?:\.(\d+))?$")
_TABLES = ("dependencies", "build-dependencies", "dev-dependencies")


def _parse_partial(text: str) -> tuple[int, ...]:
    match = _VERSION.match(text.strip())
    if not match:
        raise ValueError(f"not a Cargo version requirement component: {text!r}")
    return tuple(int(g) for g in match.groups() if g is not None)


def _pad(parts: tuple[int, ...]) -> tuple[int, int, int]:
    return (parts + (0, 0, 0))[:3]  # type: ignore[return-value]


def expand_requirement(
    req: str,
) -> tuple[tuple[int, int, int], tuple[int, int, int] | None]:
    """Return (lower inclusive, upper exclusive or None) for one requirement.

    Supports caret (explicit or bare), tilde, exact (=), and wildcard
    (1.*, 1.2.*, *) requirements. Compound (comma) requirements and
    inequality requirements are rejected rather than approximated.
    """
    text = req.strip()
    if not text or "," in text:
        raise ValueError(f"compound/empty requirement not supported: {req!r}")
    if text in ("*", "x", "X"):
        return (0, 0, 0), None
    if text.endswith(".*"):
        parts = _parse_partial(text[:-2])
        if len(parts) == 1:
            return (parts[0], 0, 0), (parts[0] + 1, 0, 0)
        if len(parts) == 2:
            return (parts[0], parts[1], 0), (parts[0], parts[1] + 1, 0)
        raise ValueError(f"wildcard takes at most two components: {req!r}")
    op, rest = "^", text
    for prefix in ("^", "~", "="):
        if text.startswith(prefix):
            op, rest = prefix, text[len(prefix) :]
            break
    else:
        if text[0] in "<>":
            raise ValueError(f"inequality requirement not an interval here: {req!r}")
    parts = _parse_partial(rest)
    lower = _pad(parts)
    if op == "=":
        if len(parts) != 3:
            raise ValueError(f"exact requirement needs three components: {req!r}")
        return lower, (lower[0], lower[1], lower[2] + 1)
    if op == "~":
        # Tilde allows patch-level changes if minor is specified,
        # minor-level changes if only major is specified.
        if len(parts) == 1:
            return lower, (lower[0] + 1, 0, 0)
        return lower, (lower[0], lower[1] + 1, 0)
    # Caret: upper bound bumps the left-most non-zero component; when the
    # specified components are all zero, it bumps the last specified one
    # (^0 := <1.0.0, ^0.0 := <0.1.0, ^0.0.0 := <0.0.1).
    for index, component in enumerate(parts):
        if component != 0:
            upper = list(lower)
            upper[index] += 1
            for j in range(index + 1, 3):
                upper[j] = 0
            return lower, tuple(upper)  # type: ignore[return-value]
    upper = list(lower)
    upper[len(parts) - 1] += 1
    return lower, tuple(upper)  # type: ignore[return-value]


def satisfies(req: str, version: str) -> bool:
    """True when a full x.y.z version lies in the requirement interval."""
    parts = _parse_partial(version)
    if len(parts) != 3:
        raise ValueError(f"candidate version needs three components: {version!r}")
    lower, upper = expand_requirement(req)
    return lower <= parts and (upper is None or parts < upper)


def dependency_tables(manifest: dict) -> dict[str, frozenset[str]]:
    """Dependency names per table, kept strictly separate.

    A dev-only or build-only dependency must never leak into the normal
    table (or vice versa); unknown dependency-like tables are rejected
    instead of being silently merged into a known one.
    """
    result: dict[str, frozenset[str]] = {}
    for key, value in manifest.items():
        if key in _TABLES:
            if not isinstance(value, dict):
                raise ValueError(f"[{key}] must be a table")
            result[key] = frozenset(value)
        elif "dependencies" in key:
            raise ValueError(f"unknown dependency table [{key}]; refusing to merge it")
    for table in _TABLES:
        result.setdefault(table, frozenset())
    return result
