#!/usr/bin/env python3
"""Shared CLI registration / compatibility inventory guard (#9442).

One shared integration registers dependency/note/journal commands
while preserving `fleet queue`/`repo-queue`; no competing CLI
writer and no second registration of the same command. Every
registered command carries a compatibility note. Pure core; live
CLI wiring stays with the umbrella.
"""
from __future__ import annotations
from dataclasses import dataclass

PRESERVED = ("fleet queue", "repo-queue")


@dataclass(frozen=True)
class Registration:
    command: str
    registrar: str = "shared"
    compatibility_note: str | None = "additive"
    replaces_preserved: bool = False


def validate(items) -> list:
    f = []
    seen = {}
    registrars = set()
    for it in items:
        p = f"{it.command}:"
        registrars.add(it.registrar)
        if it.command in seen:
            f.append(f"{p} command registered twice "
                     f"({seen[it.command]} and {it.registrar})")
        seen[it.command] = it.registrar
        if not it.compatibility_note:
            f.append(f"{p} registration without a compatibility note")
        if it.command in PRESERVED and it.replaces_preserved:
            f.append(f"{p} preserved command replaced instead of kept")
    if len(registrars) > 1:
        f.append(f"competing CLI writers: {sorted(registrars)}; one "
                 f"shared registrar")
    return f


def _self_check():
    assert validate([Registration("fleet dep"),
                     Registration("fleet queue")]) == []
    assert validate([Registration("fleet dep"),
                     Registration("fleet dep")])
    assert validate([Registration("fleet dep", registrar="a"),
                     Registration("fleet note", registrar="b")])
    assert validate([Registration("fleet queue",
                                  replaces_preserved=True)])
    print("cli_registration_inventory_guard self-check OK")


if __name__ == "__main__":
    _self_check()
