#!/usr/bin/env python3
"""Administration-by-intent router core (developing-today/code#1931).

#1931's rule: the prompt layer is a router from a sentence to a declared
operation, never an interpreter that invents behaviour. This module is
that router as a pure model:

- only operations in the declared table can ever be selected; an
  unmatched sentence is refused, not improvised;
- a tie between operations is ambiguous and refused with candidates,
  never guessed;
- arguments are typed against the operation's declared schema
  (``key=value`` tokens), unknown or mistyped arguments are refused;
- effect metadata gates execution: destructive operations require an
  explicit confirmation flag, reads and writes do not.

Bounded slice of #1931; wiring into mcpx surfaces stays on the umbrella.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field

EFFECTS = ("read", "write", "destructive")
_ARG_TYPES = ("str", "int", "bool")


@dataclass(frozen=True)
class Operation:
    name: str
    keywords: tuple[str, ...]
    args: dict[str, str] = field(default_factory=dict)  # name -> type
    required: tuple[str, ...] = ()
    effect: str = "read"

    def __post_init__(self) -> None:
        if self.effect not in EFFECTS:
            raise ValueError(f"{self.name}: unknown effect {self.effect!r}")
        for arg, kind in self.args.items():
            if kind not in _ARG_TYPES:
                raise ValueError(f"{self.name}.{arg}: unknown type {kind!r}")
        for arg in self.required:
            if arg not in self.args:
                raise ValueError(f"{self.name}: required arg {arg!r} undeclared")


@dataclass(frozen=True)
class Route:
    operation: str
    args: dict[str, object]
    effect: str


@dataclass(frozen=True)
class Refusal:
    reason: str  # unknown | ambiguous | bad_args | needs_confirmation
    detail: str
    candidates: tuple[str, ...] = ()


def _coerce(kind: str, raw: str) -> object:
    if kind == "str":
        return raw
    if kind == "int":
        return int(raw)  # raises ValueError on garbage
    if raw.lower() in ("true", "1", "yes"):
        return True
    if raw.lower() in ("false", "0", "no"):
        return False
    raise ValueError(f"not a bool: {raw!r}")


def route(
    sentence: str,
    operations: list[Operation],
    *,
    confirmed: bool = False,
) -> Route | Refusal:
    tokens = re.findall(r"[a-z0-9_]+(?:=[^\s]+)?", sentence.lower())
    words = {t for t in tokens if "=" not in t}
    raw_args = dict(t.split("=", 1) for t in tokens if "=" in t)

    scored = [(len(words & set(op.keywords)), op) for op in operations]
    scored = [(score, op) for score, op in scored if score > 0]
    if not scored:
        return Refusal("unknown", "no declared operation matches; not inventing one")
    best = max(score for score, _ in scored)
    winners = [op for score, op in scored if score == best]
    if len(winners) > 1:
        return Refusal(
            "ambiguous",
            "sentence matches multiple declared operations equally",
            candidates=tuple(sorted(op.name for op in winners)),
        )
    op = winners[0]

    unknown = sorted(set(raw_args) - set(op.args))
    if unknown:
        return Refusal("bad_args", f"{op.name}: undeclared args {unknown}")
    missing = [a for a in op.required if a not in raw_args]
    if missing:
        return Refusal("bad_args", f"{op.name}: missing required args {missing}")
    args: dict[str, object] = {}
    for name, raw in raw_args.items():
        try:
            args[name] = _coerce(op.args[name], raw)
        except ValueError:
            return Refusal(
                "bad_args", f"{op.name}.{name}: {raw!r} is not {op.args[name]}"
            )
    if op.effect == "destructive" and not confirmed:
        return Refusal(
            "needs_confirmation",
            f"{op.name} is destructive; explicit confirmation required",
            candidates=(op.name,),
        )
    return Route(operation=op.name, args=args, effect=op.effect)


def _self_check() -> None:
    ops = [
        Operation(
            "server.restart", ("restart", "server"), {"name": "str"}, ("name",), "write"
        ),
        Operation(
            "server.kill",
            ("kill", "server", "session"),
            {"name": "str"},
            ("name",),
            "destructive",
        ),
        Operation("config.get", ("get", "config"), {}, (), "read"),
    ]
    got = route("restart server name=alpha", ops)
    assert isinstance(got, Route) and got.operation == "server.restart"
    assert got.args == {"name": "alpha"}
    assert isinstance(route("frobnicate the widget", ops), Refusal)
    refused = route("kill server session name=alpha", ops)
    assert isinstance(refused, Refusal) and refused.reason == "needs_confirmation"
    ok = route("kill server session name=alpha", ops, confirmed=True)
    assert isinstance(ok, Route)
    print("mcpx_intent_router self-check ok")


if __name__ == "__main__":
    _self_check()
