#!/usr/bin/env python3
"""REST list-contract core for /api/* and /v1/* (#21544).

The pieces not covered by the landed RFC 9457 problem and
Idempotency-Key slices: opaque cursor pagination, RFC 8288 Link
headers, and Accept content negotiation.

Cursors are tamper-evident (HMAC-SHA256 over the payload) and bound to
a sort/filter fingerprint, so a cursor minted for one list query
cannot be replayed against another.  Accept negotiation honours
q-values, specificity, wildcards, and q=0 exclusions; no acceptable
representation returns None (the caller answers 406).  Route wiring in
id-web stays with the umbrella issue.
"""

import base64
import hashlib
import hmac
import json
from urllib.parse import quote

MAX_LIMIT = 200
DEFAULT_LIMIT = 50


class CursorError(ValueError):
    """Malformed, tampered, or foreign cursor."""


def _b64(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def _unb64(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def fingerprint(sort, filters):
    """Stable fingerprint binding a cursor to one list query shape."""
    canonical = json.dumps({"sort": sort, "filters": filters},
                           sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canonical.encode()).hexdigest()[:16]


def encode_cursor(last_key, sort, filters, secret):
    payload = {"v": 1, "fp": fingerprint(sort, filters),
               "last": list(last_key)}
    body = _b64(json.dumps(payload, separators=(",", ":")).encode())
    sig = _b64(hmac.new(secret, body.encode(), hashlib.sha256).digest())
    return f"{body}.{sig}"


def decode_cursor(cursor, sort, filters, secret):
    try:
        body, sig = cursor.split(".", 1)
        expected = _b64(hmac.new(secret, body.encode(),
                                 hashlib.sha256).digest())
        if not hmac.compare_digest(sig, expected):
            raise CursorError("cursor signature mismatch")
        payload = json.loads(_unb64(body))
    except CursorError:
        raise
    except Exception as exc:
        raise CursorError(f"malformed cursor: {exc}") from exc
    if payload.get("v") != 1:
        raise CursorError("unsupported cursor version")
    if payload.get("fp") != fingerprint(sort, filters):
        raise CursorError("cursor was minted for a different list query")
    if not isinstance(payload.get("last"), list):
        raise CursorError("cursor payload missing last key")
    return tuple(payload["last"])


def paginate(items, sort, filters, secret, cursor=None, limit=None):
    """One page of items (dicts with a comparable tuple "key").

    Items must already be sorted ascending by key.  Returns
    (page, next_cursor, has_more).  Limit is clamped to [1, MAX_LIMIT]
    only when explicitly out of range by clamping, never silently
    widened past MAX_LIMIT.
    """
    if limit is None:
        limit = DEFAULT_LIMIT
    if not isinstance(limit, int) or isinstance(limit, bool) or limit < 1:
        raise CursorError("limit must be a positive integer")
    limit = min(limit, MAX_LIMIT)
    start = 0
    if cursor is not None:
        last = decode_cursor(cursor, sort, filters, secret)
        while start < len(items) and tuple(items[start]["key"]) <= last:
            start += 1
    page = items[start:start + limit]
    has_more = start + limit < len(items)
    next_cursor = (encode_cursor(page[-1]["key"], sort, filters, secret)
                   if has_more and page else None)
    return page, next_cursor, has_more


def link_header(base_url, next_cursor=None, prev_cursor=None,
                first_cursor=None, last_cursor=None):
    """RFC 8288 Link header value for a paginated list response."""
    parts = []
    for rel, cursor in (("next", next_cursor), ("prev", prev_cursor),
                        ("first", first_cursor), ("last", last_cursor)):
        if cursor:
            sep = "&" if "?" in base_url else "?"
            parts.append(
                f'<{base_url}{sep}cursor={quote(cursor, safe="")}>; rel="{rel}"')
    return ", ".join(parts)


def negotiate_accept(header, available):
    """Pick a representation from available media types, or None.

    Highest q wins; ties break by specificity (exact > type/* > */*)
    then by server preference order in available.  q=0 excludes.
    """
    if not available:
        return None
    if not header:
        return available[0]
    ranges = []
    for part in header.split(","):
        bits = [b.strip() for b in part.split(";")]
        media = bits[0].lower()
        if "/" not in media:
            continue
        q = 1.0
        for param in bits[1:]:
            if param.startswith("q="):
                try:
                    q = float(param[2:])
                except ValueError:
                    q = 0.0
        q = min(max(q, 0.0), 1.0)
        specificity = 0 if media == "*/*" else 1 if media.endswith("/*") else 2
        ranges.append((media, q, specificity))
    best = None
    for index, candidate in enumerate(available):
        cand = candidate.lower()
        matched = [(q, spec) for media, q, spec in ranges
                   if media == "*/*" or media == cand
                   or (media.endswith("/*")
                       and cand.split("/", 1)[0] == media[:-2])]
        if not matched:
            continue
        # Most specific matching range decides the effective q (RFC 9110).
        q, spec = max(matched, key=lambda qs: qs[1])
        if q <= 0:
            continue
        rank = (q, spec, -index)
        if best is None or rank > best[0]:
            best = (rank, candidate)
    return best[1] if best else None


if __name__ == "__main__":
    secret = b"demo-secret"
    rows = [{"key": (i,), "id": i} for i in range(5)]
    page, nxt, more = paginate(rows, "id", {}, secret, limit=2)
    print([r["id"] for r in page], more,
          link_header("/api/files", next_cursor=nxt))
    print(negotiate_accept("text/html, application/json;q=0.9",
                           ["application/json", "text/html"]))
