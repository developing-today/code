#!/usr/bin/env python3
"""HTTP 415 Unsupported Media Type policy for state-changing handlers (#25840).

Middleware on state-changing handlers rejects a mismatched
``Content-Type`` or an unsupported ``Content-Encoding`` with 415
*before* body deserialization -- never parse first and complain
later, and never answer a media mismatch with 400/422 (the body may
be perfectly well-formed in a format the handler does not accept).
Rejections carry the hint headers that let a client fix the
request: ``Accept`` for type rejections, ``Accept-Encoding`` for
coding rejections (RFC 9110 §15.5.16).  ``identity`` encoding is
always acceptable; a body-bearing request with no Content-Type is a
415, not a guess.
"""

from __future__ import annotations

import sys

STATE_CHANGING = {"POST", "PUT", "PATCH", "DELETE"}


def _media_type(content_type: str | None) -> tuple[str, dict[str, str]]:
    if not content_type:
        return "", {}
    parts = [p.strip() for p in content_type.split(";")]
    params: dict[str, str] = {}
    for part in parts[1:]:
        if "=" in part:
            key, value = part.split("=", 1)
            params[key.strip().lower()] = value.strip().strip('"').lower()
    return parts[0].lower(), params


def decide(
    method: str,
    content_type: str | None,
    content_encoding: str | None,
    accepted_types: list[str],
    accepted_encodings: list[str] | None = None,
    accepted_charsets: list[str] | None = None,
    has_body: bool = True,
) -> dict:
    """Return {status, headers, reason}; status None means proceed.

    The decision is made from headers alone, before any body read.
    """
    accepted_encodings = [e.lower() for e in (accepted_encodings or ["identity"])]
    if "identity" not in accepted_encodings:
        accepted_encodings.append("identity")
    if method.upper() not in STATE_CHANGING or not has_body:
        return {
            "status": None,
            "headers": {},
            "reason": "not a body-bearing state-changing request",
        }

    encoding = (content_encoding or "identity").strip().lower()
    # Stacked codings (e.g. "gzip, br") are accepted only if every
    # layer is supported; partial decode is never attempted.
    layers = [layer.strip() for layer in encoding.split(",") if layer.strip()]
    unsupported = [layer for layer in layers if layer not in accepted_encodings]
    if unsupported:
        return {
            "status": 415,
            "headers": {"Accept-Encoding": ", ".join(accepted_encodings)},
            "reason": f"unsupported Content-Encoding {unsupported[0]!r}; rejected before body parsing",
        }

    media, params = _media_type(content_type)
    accepted = [t.lower() for t in accepted_types]
    if not media:
        return {
            "status": 415,
            "headers": {"Accept": ", ".join(accepted)},
            "reason": "body-bearing request without Content-Type; type is never guessed",
        }
    if media not in accepted:
        return {
            "status": 415,
            "headers": {"Accept": ", ".join(accepted)},
            "reason": f"Content-Type {media!r} not accepted; rejected before body parsing",
        }
    charset = params.get("charset")
    if charset and accepted_charsets is not None:
        if charset not in [c.lower() for c in accepted_charsets]:
            return {
                "status": 415,
                "headers": {"Accept": ", ".join(accepted)},
                "reason": f"charset {charset!r} not accepted for {media}",
            }
    return {"status": None, "headers": {}, "reason": "media type and encoding accepted"}


def audit_handler_config(config: dict) -> list[str]:
    """A handler config must check media before parsing, with hints."""
    findings: list[str] = []
    if config.get("check_order") != "media-before-body":
        findings.append(
            "media check must run before body deserialization (check_order)"
        )
    if config.get("mismatch_status") != 415:
        findings.append(
            f"media mismatch status {config.get('mismatch_status')!r} must be 415, not 400/422"
        )
    if not config.get("accept_hint"):
        findings.append("415 type rejections must carry an Accept hint header")
    if not config.get("accept_encoding_hint"):
        findings.append(
            "415 coding rejections must carry an Accept-Encoding hint header"
        )
    if config.get("guess_missing_content_type"):
        findings.append("missing Content-Type must be 415, never guessed from the body")
    return findings


def _self_check() -> int:
    ok = decide(
        "POST",
        "application/json; charset=utf-8",
        "gzip",
        ["application/json"],
        ["identity", "gzip"],
        ["utf-8"],
    )
    assert ok["status"] is None
    bad_type = decide("POST", "text/csv", None, ["application/json"])
    assert bad_type["status"] == 415 and "Accept" in bad_type["headers"]
    bad_coding = decide(
        "PUT", "application/json", "br", ["application/json"], ["identity", "gzip"]
    )
    assert bad_coding["status"] == 415 and "Accept-Encoding" in bad_coding["headers"]
    assert (
        decide("GET", None, None, ["application/json"], has_body=False)["status"]
        is None
    )
    assert (
        audit_handler_config(
            {
                "check_order": "media-before-body",
                "mismatch_status": 415,
                "accept_hint": True,
                "accept_encoding_hint": True,
            }
        )
        == []
    )
    print("http_415_media_policy self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
