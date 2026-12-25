#!/usr/bin/env python3
"""Async batch consumer Span Links pattern (issue #25154).

A batch consumer span has many causal producers. Parenting it to
one message's SpanContext drops the other producer traces; the
OpenTelemetry pattern is one consumer span carrying a Span Link
per consumed message. This module builds that span shape and
audits consumer configs for the dropping anti-pattern, with
explicit accounting for invalid contexts, duplicates, and link
limits (truncation is counted, never silent).
"""

DEFAULT_MAX_LINKS = 128


def _valid_context(ctx):
    if not isinstance(ctx, dict):
        return False
    trace_id = ctx.get("trace_id") or ""
    span_id = ctx.get("span_id") or ""
    if len(trace_id) != 32 or len(span_id) != 16:
        return False
    try:
        int(trace_id, 16)
        int(span_id, 16)
    except ValueError:
        return False
    return int(trace_id, 16) != 0 and int(span_id, 16) != 0


def build_batch_span(messages, max_links=DEFAULT_MAX_LINKS, parent=None):
    """Build a consumer span dict with one link per message.

    messages: iterable of dicts with optional 'context' SpanContext
    and 'attributes'. Invalid/missing contexts and duplicates are
    counted in the result, not silently dropped.
    """
    if max_links <= 0:
        raise ValueError("max_links must be positive")
    links = []
    seen = set()
    invalid = duplicates = truncated = 0
    for msg in messages:
        ctx = (msg or {}).get("context")
        if not _valid_context(ctx):
            invalid += 1
            continue
        key = (ctx["trace_id"].lower(), ctx["span_id"].lower())
        if key in seen:
            duplicates += 1
            continue
        seen.add(key)
        if len(links) >= max_links:
            truncated += 1
            continue
        links.append(
            {
                "trace_id": key[0],
                "span_id": key[1],
                "attributes": dict(msg.get("attributes") or {}),
            }
        )
    return {
        "name": "batch consume",
        "kind": "consumer",
        "parent": parent,
        "links": links,
        "message_count": len(messages),
        "invalid_contexts": invalid,
        "duplicate_contexts": duplicates,
        "truncated_links": truncated,
    }


def audit_consumer_config(cfg):
    """Findings for a batch consumer tracing config."""
    findings = []
    if cfg.get("batch_size", 1) > 1 and not cfg.get("span_links", False):
        findings.append(
            "batch consumer without Span Links: secondary producer "
            "traces are dropped (parent-only fan-in)"
        )
    if cfg.get("parent_from_first_message", False) and cfg.get("batch_size", 1) > 1:
        findings.append(
            "consumer span parented to first message only: other "
            "producers become unreachable; use links for all"
        )
    if not cfg.get("count_dropped_contexts", False):
        findings.append(
            "invalid/missing message contexts not counted: link loss would be silent"
        )
    limit = cfg.get("max_links")
    if limit is not None and limit <= 0:
        findings.append("max_links must be positive")
    if cfg.get("batch_size", 1) > (limit or DEFAULT_MAX_LINKS) and not cfg.get(
        "count_truncated_links", False
    ):
        findings.append("batch_size exceeds link limit without truncation accounting")
    return findings


def main():
    msgs = [
        {"context": {"trace_id": "a" * 32, "span_id": "b" * 16}},
        {"context": {"trace_id": "c" * 32, "span_id": "d" * 16}},
        {"context": None},
    ]
    span = build_batch_span(msgs)
    assert len(span["links"]) == 2
    assert span["invalid_contexts"] == 1
    assert (
        audit_consumer_config(
            {
                "batch_size": 10,
                "span_links": True,
                "count_dropped_contexts": True,
                "count_truncated_links": True,
            }
        )
        == []
    )
    print("otel-batch-span-links ok: 2 links, 1 invalid counted")


if __name__ == "__main__":
    main()
