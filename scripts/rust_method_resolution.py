#!/usr/bin/env python3
"""Rust method-call resolution matrix (#29443).

Models candidate receiver construction order for developing-today/code
crates: at each deref step, inherent methods are probed before in-scope
trait methods, and receiver adjustments are tried by-value, then &T,
then &mut T, then raw pointers. Ambiguity at one step is an error that
only UFCS disambiguates -- it never falls through to a later step.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass

RECEIVER_PROBES = ("value", "&T", "&mut T", "*const T", "*mut T")


@dataclass(frozen=True)
class Method:
    name: str
    receiver: str  # one of RECEIVER_PROBES
    kind: str  # "inherent" or "trait"
    owner: str  # type (inherent) or trait name
    deref_step: int = 0  # 0 = receiver type itself, 1 = *receiver, ...

    def __post_init__(self):
        if self.receiver not in RECEIVER_PROBES:
            raise ValueError(f"bad receiver probe: {self.receiver!r}")
        if self.kind not in ("inherent", "trait"):
            raise ValueError(f"bad method kind: {self.kind!r}")
        if self.deref_step < 0:
            raise ValueError("deref_step must be >= 0")


def candidate_order(methods, name: str) -> list[Method]:
    """All candidates for `name` in probe order.

    Sort key: deref step first (closer receiver wins), then inherent
    before trait, then receiver probe order. Stable within a bucket so
    ambiguity detection sees every peer.
    """
    cands = [m for m in methods if m.name == name]
    return sorted(
        cands,
        key=lambda m: (
            m.deref_step,
            0 if m.kind == "inherent" else 1,
            RECEIVER_PROBES.index(m.receiver),
        ),
    )


class AmbiguousMethod(Exception):
    pass


class NoMethod(Exception):
    pass


def resolve(methods, name: str) -> Method:
    """Pick the winning method or raise NoMethod / AmbiguousMethod."""
    ordered = candidate_order(methods, name)
    if not ordered:
        raise NoMethod(name)
    first = ordered[0]
    peers = [
        m
        for m in ordered[1:]
        if (m.deref_step, m.kind, m.receiver)
        == (first.deref_step, first.kind, first.receiver)
    ]
    if peers:
        owners = ", ".join(sorted({first.owner, *(p.owner for p in peers)}))
        raise AmbiguousMethod(f"{name} is ambiguous between {owners}; use UFCS")
    return first


def ufcs(type_name: str, method: Method, args: str = "") -> str:
    """Fully-qualified call syntax that disambiguates a trait method."""
    if method.kind == "inherent":
        return f"{type_name}::{method.name}({args})"
    return f"<{type_name} as {method.owner}>::{method.name}({args})"


def unsized_coercion(source: str, target: str, impls=()) -> bool:
    """Whether &source coerces to &target by unsizing.

    Covers array-to-slice and concrete-to-dyn-Trait (only when the
    trait is in `impls`); everything else is refused, not guessed.
    """
    s, t = source.strip(), target.strip()
    if s == t:
        return True
    if (
        s.startswith("[")
        and "; " in s
        and s.endswith("]")
        and t.startswith("[")
        and t.endswith("]")
        and ";" not in t
    ):
        return s[1 : s.index(";")].strip() == t[1:-1].strip()
    if t.startswith("dyn "):
        return t[4:].strip() in set(impls)
    return False


def validate_matrix(rows) -> list[str]:
    """Check documented matrix rows: dicts with methods/name/expect.

    expect is an owner name, "ambiguous", or "none".
    """
    errors = []
    for i, row in enumerate(rows):
        try:
            winner = resolve(row["methods"], row["name"])
            got = winner.owner
        except AmbiguousMethod:
            got = "ambiguous"
        except NoMethod:
            got = "none"
        if got != row["expect"]:
            errors.append(f"row {i}: expected {row['expect']!r}, got {got!r}")
    return errors


def _self_check() -> None:
    methods = [
        Method("len", "&T", "trait", "Sized2"),
        Method("len", "&T", "inherent", "Vec"),
        Method("len", "value", "inherent", "Inner", deref_step=1),
    ]
    assert resolve(methods, "len").owner == "Vec"
    assert (
        ufcs("Vec", Method("len", "&T", "trait", "Sized2")) == "<Vec as Sized2>::len()"
    )
    assert unsized_coercion("[u8; 4]", "[u8]")
    assert not unsized_coercion("u8", "dyn Read", impls=())
    print("rust_method_resolution: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
