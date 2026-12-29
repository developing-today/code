#!/usr/bin/env python3
"""RFC 9110 trailer-field merging guard — issue #25654.

Trailer fields must never be merged into the header map when they are
framing, routing, authentication, or response-control fields: a sender
could otherwise smuggle a second Content-Length / Authorization past
checks that already ran on the headers. `TE: trailers` is preserved
end-to-end so streaming/gRPC peers still learn trailers are accepted.
"""

from __future__ import annotations

from dataclasses import dataclass, field

# RFC 9110 §6.5.1: fields that must not appear in trailers (framing,
# routing, request modifiers, authentication, response control/data).
FORBIDDEN_TRAILERS = frozenset(
    {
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
        "if-match",
        "if-none-match",
        "if-modified-since",
        "if-unmodified-since",
        "if-range",
        "authorization",
        "proxy-authenticate",
        "proxy-authorization",
        "www-authenticate",
        "age",
        "expires",
        "date",
        "location",
        "retry-after",
        "vary",
        "warning",
        "content-encoding",
        "content-type",
        "content-range",
        "set-cookie",
    }
)


@dataclass
class MergeResult:
    headers: dict[str, list[str]]
    merged: list[str] = field(default_factory=list)
    rejected: list[str] = field(default_factory=list)


def _norm(name: str) -> str:
    return name.strip().lower()


def merge_trailers(
    headers: dict[str, list[str]],
    trailers: list[tuple[str, str]],
    declared: list[str] | None = None,
) -> MergeResult:
    """Merge allowed trailers into a copy of headers; reject forbidden.

    When a `Trailer` declaration was sent, undeclared trailer fields
    are also rejected (a recipient need only honour declared fields).
    """
    result = MergeResult(headers={_norm(k): list(v) for k, v in headers.items()})
    declared_set = None if declared is None else {_norm(d) for d in declared}
    for name, value in trailers:
        key = _norm(name)
        if key in FORBIDDEN_TRAILERS:
            result.rejected.append(key)
            continue
        if declared_set is not None and key not in declared_set:
            result.rejected.append(key)
            continue
        result.headers.setdefault(key, []).append(value)
        result.merged.append(key)
    return result


def preserve_te_trailers(headers: dict[str, list[str]]) -> dict[str, list[str]]:
    """Return headers with `TE: trailers` kept (other TE values dropped).

    TE is hop-by-hop except the `trailers` token, which a proxy must
    forward so the next hop knows trailers will be accepted.
    """
    out: dict[str, list[str]] = {}
    for name, values in headers.items():
        key = _norm(name)
        if key == "te":
            tokens = [t.strip().lower() for v in values for t in v.split(",")]
            if "trailers" in tokens:
                out["te"] = ["trailers"]
            continue
        out[key] = list(values)
    return out


def main() -> int:
    merged = merge_trailers(
        {"content-type": ["application/grpc"]},
        [
            ("grpc-status", "0"),
            ("Content-Length", "999"),
            ("Authorization", "Bearer x"),
            ("Set-Cookie", "a=b"),
        ],
        declared=["grpc-status"],
    )
    assert merged.merged == ["grpc-status"]
    assert merged.rejected == ["content-length", "authorization", "set-cookie"]
    assert "authorization" not in merged.headers
    assert preserve_te_trailers({"TE": ["gzip, trailers"]}) == {"te": ["trailers"]}
    assert preserve_te_trailers({"TE": ["gzip"]}) == {}
    print("http_trailer_fields ok: forbidden trailers never merge, TE kept")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
