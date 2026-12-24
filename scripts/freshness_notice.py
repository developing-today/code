#!/usr/bin/env python3
"""Freshness-notice envelope for orchestration-pass (#5715).

Contract: publish a source invalidation only after the durable
commit of verified source changes; retries after commit are
idempotent under a stable run/source-generation key; a failed
durable commit emits nothing and stays retryable. This helper is
the producer-side envelope builder + dedupe ledger; it carries no
credentials or raw webhook bodies.
"""
import hashlib
import json

SCHEMA = "freshness-notice:v1"
_FORBIDDEN = ("token", "secret", "password", "authorization", "webhook_body")


def idempotency_key(source, scope, generation):
    raw = f"{source}\x00{scope}\x00{generation}".encode()
    return hashlib.sha256(raw).hexdigest()


def build_notice(*, source, scope, reason, generation, committed_at,
                 durable_commit):
    if not durable_commit:
        raise ValueError("no notice before durable commit; retry after commit")
    for name, value in (("source", source), ("scope", scope),
                        ("reason", reason), ("generation", generation)):
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"{name} must be a non-empty string")
        lowered = value.lower()
        if any(word in lowered for word in _FORBIDDEN):
            raise ValueError(f"{name} must not carry credentials/raw bodies")
    return {
        "schema": SCHEMA,
        "source": source,
        "scope": scope,
        "reason": reason,
        "generation": generation,
        "committed_at": committed_at,
        "idempotency_key": idempotency_key(source, scope, generation),
    }


class NoticeLedger:
    """Retry dedupe: same key publishes once; new generation re-publishes."""

    def __init__(self):
        self._seen = set()

    def publish(self, notice):
        key = notice["idempotency_key"]
        if key in self._seen:
            return False
        self._seen.add(key)
        return True

    def dump(self):
        return json.dumps(sorted(self._seen))
