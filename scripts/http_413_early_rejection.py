#!/usr/bin/env python3
"""Early 413 Content Too Large rejection policy (#25830).

Upload endpoints must enforce a bounded streaming body cap and
reject early: an over-cap Content-Length is refused with 413
before the body is read, and a chunked/streamed body is aborted
the moment the running count crosses the cap -- never buffered
whole and measured afterwards (that is the memory-exhaustion hole
the cap exists to close). Retry-After belongs only to transient
backpressure limits; attaching it to a permanent size cap tells
clients to retry a request that can never succeed. 411 Length
Required is reserved strictly for handlers that genuinely require
upfront Content-Length; everyone else accepts chunked bodies under
the same streaming cap.
"""

import sys

__all__ = ["decide", "audit_endpoint", "validate_rejection"]


def decide(endpoint, headers, bytes_seen=0):
    """Action for one request against an upload endpoint config.

    endpoint: {max_body_bytes, requires_content_length,
    streaming (bool: counts while reading), buffers_whole_body}
    headers: case-insensitive mapping. Returns (action, status):
    action in accept / reject_early / abort_stream / length_required.
    """
    cap = endpoint.get("max_body_bytes")
    if not isinstance(cap, int) or isinstance(cap, bool) or cap <= 0:
        raise ValueError("endpoint max_body_bytes must be a positive int")
    hdrs = {str(k).lower(): str(v) for k, v in (headers or {}).items()}
    raw_cl = hdrs.get("content-length")
    if raw_cl is not None:
        try:
            content_length = int(raw_cl)
        except ValueError:
            return ("reject_early", 400)
        if content_length < 0:
            return ("reject_early", 400)
        if content_length > cap:
            # Refuse before reading a single body octet.
            return ("reject_early", 413)
        return ("accept", None)
    # No Content-Length: chunked or unknown-length stream.
    if endpoint.get("requires_content_length"):
        return ("length_required", 411)
    if bytes_seen > cap:
        return ("abort_stream", 413)
    return ("accept", None)


def validate_rejection(status, reason, headers):
    """Findings for a rejection response's Retry-After discipline."""
    findings = []
    hdrs = {str(k).lower(): str(v) for k, v in (headers or {}).items()}
    retry_after = hdrs.get("retry-after")
    if status == 413 and reason == "size_cap" and retry_after is not None:
        findings.append(
            "413 for a permanent size cap must not carry Retry-After: "
            "the identical request can never succeed"
        )
    if status == 413 and reason == "backpressure" and retry_after is None:
        findings.append(
            "413 for transient backpressure should carry Retry-After "
            "so clients back off instead of hammering"
        )
    if retry_after is not None:
        try:
            seconds = int(retry_after)
            if seconds < 0 or seconds > 86400:
                findings.append(f"Retry-After {seconds}s out of sane bounds 0..86400")
        except ValueError:
            pass  # HTTP-date form is also legal.
    if status == 411 and reason != "requires_content_length":
        findings.append(
            "411 Length Required is only for handlers that require "
            "upfront Content-Length"
        )
    return findings


def audit_endpoint(endpoint):
    """Configuration findings for one upload endpoint."""
    findings = []
    cap = endpoint.get("max_body_bytes")
    if not isinstance(cap, int) or isinstance(cap, bool) or cap <= 0:
        findings.append("upload endpoint needs a positive max_body_bytes streaming cap")
    if endpoint.get("buffers_whole_body"):
        findings.append(
            "buffers whole body before cap check: cap must be "
            "enforced while streaming, aborting at the cap"
        )
    if not endpoint.get("streaming", True):
        findings.append(
            "non-streaming body handling cannot reject early; "
            "count bytes as they arrive"
        )
    if endpoint.get("requires_content_length") and not endpoint.get(
        "content_length_reason"
    ):
        findings.append(
            "requires_content_length (411) needs a recorded reason; "
            "default is to accept chunked under the streaming cap"
        )
    if endpoint.get("retry_after_on_size_cap"):
        findings.append(
            "Retry-After on size-cap 413 invites futile retries; "
            "reserve it for transient backpressure"
        )
    if endpoint.get("drain_body_on_reject"):
        findings.append(
            "draining an over-cap body before responding defeats "
            "early rejection; respond 413 and close/reset"
        )
    return findings


def _self_check():
    ep = {"max_body_bytes": 1024, "streaming": True}
    assert decide(ep, {"Content-Length": "2048"}) == ("reject_early", 413)
    assert decide(ep, {"Content-Length": "512"}) == ("accept", None)
    assert decide(ep, {}, bytes_seen=2048) == ("abort_stream", 413)
    assert decide(dict(ep, requires_content_length=True), {}) == (
        "length_required",
        411,
    )
    assert audit_endpoint(ep) == []
    print("http_413_early_rejection self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
