#!/usr/bin/env python3
"""Pipeline-qualified async vectorization guard (#10171).

Accepted content is queued asynchronously with exact
provider/model/revision/preprocess identity; storage is idempotent
per full pipeline identity, differing model versions remain
separate, and unsigned/invalid derived artifacts are rejected
before indexing. Pure core; live embedder wiring stays with the
umbrella.
"""
from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class VectorJob:
    content_id: str
    provider: str | None = "local"
    model: str | None = "bge-m3"
    revision: str | None = "r1"
    preprocess: str | None = "v1"
    signed: bool = True
    valid: bool = True
    indexed: bool = True
    vectors_stored: int = 1


def _identity(j):
    return (j.content_id, j.provider, j.model, j.revision,
            j.preprocess)


def validate(items) -> list:
    f = []
    seen = {}
    for it in items:
        p = f"{it.content_id}:"
        for field in ("provider", "model", "revision", "preprocess"):
            if not getattr(it, field):
                f.append(f"{p} pipeline identity missing {field}")
        if it.indexed and not it.signed:
            f.append(f"{p} unsigned derived artifact indexed")
        if it.indexed and not it.valid:
            f.append(f"{p} invalid derived artifact indexed")
        if it.vectors_stored > 1:
            f.append(f"{p} duplicate delivery stored "
                     f"{it.vectors_stored} vectors for one pipeline "
                     f"identity")
        ident = _identity(it)
        if ident in seen:
            f.append(f"{p} duplicate job for full pipeline identity "
                     f"{ident[1:]}")
        seen[ident] = it
    return f


def _self_check():
    assert validate([VectorJob("c1")]) == []
    assert validate([VectorJob("c1"), VectorJob("c1")])
    assert validate([VectorJob("c1"),
                     VectorJob("c1", revision="r2")]) == []
    assert validate([VectorJob("c1", signed=False)])
    print("vectorization_pipeline_guard self-check OK")


if __name__ == "__main__":
    _self_check()
