#!/usr/bin/env python3
"""Authority-bound KeysetCursorV2 pure core (#21519, IDEA-0568/0566).

The cursor a paged graph query hands back binds everything a resumed
page must not silently change: the query digest, the snapshot anchor,
the policy epoch, a hash of the capability scope, and the last
(sort_key, assertion_id) emitted.  Resuming under a different query,
snapshot, policy or scope is a named refusal, not a wrong page.
Encoding is canonical base64url JSON with an HMAC integrity tag
(key injected by the host); page slicing over pre-sorted rows costs
the page, not the offset.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import json

CURSOR_VERSION = 2
_FIELDS = (
    "query_digest",
    "snapshot_anchor",
    "policy_epoch",
    "cap_scope_hash",
    "last_sort_key",
    "last_assertion_id",
)


class CursorRefusal(ValueError):
    """A named refusal to issue or resume from a cursor."""


def _canonical(payload: dict) -> bytes:
    return json.dumps(payload, sort_keys=True, separators=(",", ":")).encode()


def issue_cursor(
    *,
    query_digest: str,
    snapshot_anchor: str,
    policy_epoch: int,
    cap_scope_hash: str,
    last_sort_key: str,
    last_assertion_id: str,
    key: bytes,
) -> str:
    payload = {
        "v": CURSOR_VERSION,
        "query_digest": query_digest,
        "snapshot_anchor": snapshot_anchor,
        "policy_epoch": policy_epoch,
        "cap_scope_hash": cap_scope_hash,
        "last_sort_key": last_sort_key,
        "last_assertion_id": last_assertion_id,
    }
    for field in _FIELDS:
        value = payload[field]
        if field == "policy_epoch":
            if not isinstance(value, int) or value < 0:
                raise CursorRefusal("policy_epoch must be an int >= 0")
        elif not isinstance(value, str) or not value:
            raise CursorRefusal(f"{field} must be a non-empty string")
    tag = hmac.new(
        key, b"id.keyset-cursor/v2\x00" + _canonical(payload), hashlib.sha256
    ).hexdigest()
    blob = _canonical({**payload, "tag": tag})
    return base64.urlsafe_b64encode(blob).decode().rstrip("=")


def decode_cursor(token: str, *, key: bytes) -> dict:
    try:
        padded = token + "=" * (-len(token) % 4)
        payload = json.loads(base64.urlsafe_b64decode(padded))
    except Exception as exc:
        raise CursorRefusal("cursor is not decodable") from exc
    if not isinstance(payload, dict) or payload.get("v") != CURSOR_VERSION:
        raise CursorRefusal("cursor version is not KeysetCursorV2")
    tag = payload.pop("tag", None)
    expected = hmac.new(
        key, b"id.keyset-cursor/v2\x00" + _canonical(payload), hashlib.sha256
    ).hexdigest()
    if not isinstance(tag, str) or not hmac.compare_digest(tag, expected):
        raise CursorRefusal("cursor integrity tag mismatch")
    return payload


def resume_cursor(
    token: str,
    *,
    query_digest: str,
    snapshot_anchor: str,
    policy_epoch: int,
    cap_scope_hash: str,
    key: bytes,
) -> tuple[str, str]:
    """Validate a resume; returns the (sort_key, assertion_id) to page after."""
    payload = decode_cursor(token, key=key)
    checks = (
        ("query_digest", query_digest, "cursor was issued for another query"),
        (
            "snapshot_anchor",
            snapshot_anchor,
            "cursor snapshot anchor is stale; restart the query",
        ),
        (
            "policy_epoch",
            policy_epoch,
            "policy epoch changed since the cursor was issued",
        ),
        (
            "cap_scope_hash",
            cap_scope_hash,
            "capability scope changed since the cursor was issued",
        ),
    )
    for field, current, message in checks:
        if payload[field] != current:
            raise CursorRefusal(message)
    return payload["last_sort_key"], payload["last_assertion_id"]


def page_after(
    rows: list[dict], *, after: tuple[str, str] | None, page_size: int
) -> tuple[list[dict], tuple[str, str] | None]:
    """Slice one page from rows pre-sorted by (sort_key, assertion_id).

    Returns (page, last_key) where last_key is None when the page
    exhausts the rows -- the caller issues no further cursor then.
    """
    if page_size <= 0:
        raise CursorRefusal("page_size must be > 0")
    keys = [(r["sort_key"], r["assertion_id"]) for r in rows]
    if keys != sorted(keys) or len(set(keys)) != len(keys):
        raise CursorRefusal("rows must be strictly sorted by keyset key")
    start = 0
    if after is not None:
        start = next((i for i, k in enumerate(keys) if k > after), len(rows))
    page = rows[start : start + page_size]
    if start + page_size >= len(rows) or not page:
        return page, None
    last = page[-1]
    return page, (last["sort_key"], last["assertion_id"])


def _self_check() -> None:
    key = b"test-key"
    token = issue_cursor(
        query_digest="q1",
        snapshot_anchor="s1",
        policy_epoch=3,
        cap_scope_hash="c1",
        last_sort_key="k9",
        last_assertion_id="a9",
        key=key,
    )
    assert resume_cursor(
        token,
        query_digest="q1",
        snapshot_anchor="s1",
        policy_epoch=3,
        cap_scope_hash="c1",
        key=key,
    ) == ("k9", "a9")
    rows = [{"sort_key": f"k{i}", "assertion_id": f"a{i}"} for i in range(5)]
    page, last = page_after(rows, after=("k1", "a1"), page_size=2)
    assert [r["sort_key"] for r in page] == ["k2", "k3"] and last == ("k3", "a3")
    print("graph_keyset_cursor self-check ok")


if __name__ == "__main__":
    _self_check()
