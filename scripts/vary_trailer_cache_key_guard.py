#!/usr/bin/env python3
"""Vary / Trailer cache-key and trailing-metadata guard (#25758).

RFC 9110 sections 12.5.5 and 6.5.1, RFC 9111 section 4.1: a
stored response with `Vary: *` must never be reused without
successful revalidation; other Vary fields join the cache key, so
unbounded Vary cardinality explodes stored variants. Trailer
fields must be declared in the Trailer header, must not carry
framing (Transfer-Encoding, Content-Length, Trailer), request
modifiers (Host, Cache-Control, Expect, Max-Forwards, Pragma,
Range, TE), authentication, or representation-determining fields
(Content-Encoding, Content-Type, Content-Range). Pure core;
live caches/servers stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_VARY_FIELDS = 6
MAX_VARIANTS = 64
_FORBIDDEN_TRAILER = {
    "transfer-encoding",
    "content-length",
    "trailer",
    "host",
    "cache-control",
    "expect",
    "max-forwards",
    "pragma",
    "range",
    "te",
    "authorization",
    "www-authenticate",
    "cookie",
    "set-cookie",
    "content-encoding",
    "content-type",
    "content-range",
}


@dataclass(frozen=True)
class StoredResponse:
    cache: str
    vary: tuple = ("accept-encoding",)  # lower-case field names
    reused_without_revalidation: bool = False
    key_includes_vary: bool = True
    variant_count: int = 2
    trailer_declared: tuple = ()
    trailer_sent: tuple = ()
    te_trailers: bool = True  # request sent TE: trailers


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.cache}:"
        vary = tuple(v.lower() for v in it.vary)
        if "*" in vary:
            if len(vary) > 1:
                f.append(f"{p} Vary: * combined with other fields {vary}")
            if it.reused_without_revalidation:
                f.append(f"{p} Vary: * response reused without revalidation")
        elif vary and not it.key_includes_vary:
            f.append(f"{p} cache key omits Vary fields {vary}")
        if len(vary) > MAX_VARY_FIELDS:
            f.append(
                f"{p} {len(vary)} Vary fields exceeds "
                f"cardinality bound {MAX_VARY_FIELDS}"
            )
        if len(set(vary)) != len(vary):
            f.append(f"{p} duplicate Vary field in {vary}")
        if it.variant_count > MAX_VARIANTS:
            f.append(
                f"{p} {it.variant_count} stored variants exceeds bound {MAX_VARIANTS}"
            )
        if it.variant_count < 0:
            f.append(f"{p} variant count cannot be negative")
        declared = {t.lower() for t in it.trailer_declared}
        for field in it.trailer_sent:
            lf = field.lower()
            if lf in _FORBIDDEN_TRAILER:
                f.append(f"{p} forbidden trailer field {field}")
            if lf not in declared:
                f.append(f"{p} trailer field {field} not declared in Trailer header")
        if it.trailer_sent and not it.te_trailers:
            f.append(f"{p} trailers sent without TE: trailers")
    return f


def _sound():
    return StoredResponse(
        "edge", trailer_declared=("x-checksum",), trailer_sent=("x-checksum",)
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [StoredResponse("edge", vary=("*",), reused_without_revalidation=True)]
    )
    assert validate(
        [StoredResponse("edge", vary=("accept-encoding",), key_includes_vary=False)]
    )
    assert validate(
        [
            StoredResponse(
                "edge",
                trailer_declared=("content-length",),
                trailer_sent=("content-length",),
            )
        ]
    )
    print("vary_trailer_cache_key_guard self-check OK")


if __name__ == "__main__":
    _self_check()
