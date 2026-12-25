#!/usr/bin/env python3
"""External attribution and uncertain-origin guard (#9432).

Trusted principal/operation provenance is recorded, never
inferred: an event whose origin is uncertain is classified
uncertain (not silently attributed to a principal), external
attribution names its source, and there is no second activity
classifier or duplicate writer. Pure core; live authority wiring
stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Attribution:
    event: str
    principal: str | None = "felix"
    operation: str | None = "claim"
    origin_certain: bool = True
    classified_as: str = "attributed"  # attributed | uncertain
    external_source: str | None = None
    classifier_count: int = 1
    writer_count: int = 1


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.event}:"
        if not it.origin_certain and it.classified_as != "uncertain":
            f.append(
                f"{p} uncertain origin classified as "
                f"{it.classified_as!r}, not 'uncertain'"
            )
        if it.classified_as == "attributed":
            if not it.principal:
                f.append(f"{p} attributed without a principal")
            if not it.operation:
                f.append(f"{p} attributed without an operation")
        if it.external_source is not None and not it.external_source:
            f.append(f"{p} external attribution with empty source")
        if it.classifier_count != 1:
            f.append(
                f"{p} {it.classifier_count} activity classifiers; "
                f"exactly one canonical classifier"
            )
        if it.writer_count != 1:
            f.append(f"{p} {it.writer_count} writers; no duplicate writer")
    return f


def _self_check():
    assert validate([Attribution("e1")]) == []
    assert validate([Attribution("e1", origin_certain=False)])
    assert (
        validate(
            [
                Attribution(
                    "e1",
                    origin_certain=False,
                    classified_as="uncertain",
                    principal=None,
                    operation=None,
                )
            ]
        )
        == []
    )
    assert validate([Attribution("e1", classifier_count=2)])
    print("external_attribution_guard self-check OK")


if __name__ == "__main__":
    _self_check()
