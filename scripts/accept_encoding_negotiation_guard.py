#!/usr/bin/env python3
"""Accept-Encoding / Content-Encoding negotiation guard (#25774).

RFC 9110 sections 8.4 and 12.5.3: no Accept-Encoding field means
any content coding is acceptable; an empty field means only
identity; `identity;q=0` (or `*;q=0` with no identity entry)
refuses the unencoded form, so a server with no acceptable coding
answers 406 rather than sending identity anyway. Proxies must not
transform when Cache-Control carries no-transform, and
Content-Encoding lists applied codings in application order.
Pure core; live handlers/proxies stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

_KNOWN = {"gzip", "deflate", "br", "zstd", "compress", "identity"}


def parse_accept_encoding(value):
    """None = field absent; {} = empty field; else {coding: q}."""
    if value is None:
        return None
    value = value.strip()
    if not value:
        return {}
    out = {}
    for part in value.split(","):
        part = part.strip()
        if not part:
            continue
        bits = [b.strip() for b in part.split(";")]
        coding = bits[0].lower()
        q = 1.0
        for param in bits[1:]:
            if param.startswith("q="):
                try:
                    q = float(param[2:])
                except ValueError:
                    q = -1.0
        out[coding] = q
    return out


def acceptable(parsed, coding: str) -> bool:
    if parsed is None:
        return True
    if coding in parsed:
        return parsed[coding] > 0
    if "*" in parsed:
        return parsed["*"] > 0
    # Unlisted codings (identity included) are acceptable only
    # when nothing refuses them; an empty field allows identity
    # alone.
    if not parsed:
        return coding == "identity"
    return coding == "identity"


@dataclass(frozen=True)
class Negotiation:
    handler: str
    accept_encoding: str | None = "gzip"
    sent_coding: str = "gzip"
    status: int = 200
    content_encoding: tuple = ("gzip",)  # application order
    proxy_transformed: bool = False
    cache_control: str = ""


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.handler}:"
        parsed = parse_accept_encoding(it.accept_encoding)
        if parsed:
            for coding, q in parsed.items():
                if not 0.0 <= q <= 1.0:
                    f.append(f"{p} qvalue {q} for {coding} outside 0..1")
                if coding != "*" and coding not in _KNOWN:
                    f.append(
                        f"{p} unknown content coding {coding!r} in Accept-Encoding"
                    )
        if it.status == 200:
            if not acceptable(parsed, it.sent_coding):
                f.append(
                    f"{p} sent {it.sent_coding} although Accept-Encoding refuses it"
                )
            if it.sent_coding == "identity" and it.content_encoding:
                f.append(
                    f"{p} identity sent but Content-Encoding "
                    f"lists {it.content_encoding}"
                )
            if (
                it.sent_coding != "identity"
                and it.sent_coding not in it.content_encoding
            ):
                f.append(
                    f"{p} sent {it.sent_coding} missing from "
                    f"Content-Encoding {it.content_encoding}"
                )
            if len(set(it.content_encoding)) != len(it.content_encoding):
                f.append(
                    f"{p} duplicate coding in Content-Encoding {it.content_encoding}"
                )
        if it.status == 406 and any(acceptable(parsed, c) for c in _KNOWN):
            f.append(f"{p} 406 although an acceptable coding exists")
        if it.proxy_transformed and "no-transform" in it.cache_control.lower():
            f.append(f"{p} proxy transformed despite Cache-Control: no-transform")
    return f


def _sound():
    return Negotiation("download")


def _self_check():
    assert validate([_sound()]) == []
    assert acceptable(None, "br")
    assert acceptable(parse_accept_encoding(""), "identity")
    assert not acceptable(parse_accept_encoding(""), "gzip")
    assert not acceptable(parse_accept_encoding("gzip, identity;q=0"), "identity")
    assert not acceptable(parse_accept_encoding("*;q=0"), "identity")
    assert validate(
        [
            Negotiation(
                "download",
                accept_encoding="identity;q=0",
                sent_coding="identity",
                content_encoding=(),
            )
        ]
    )
    print("accept_encoding_negotiation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
