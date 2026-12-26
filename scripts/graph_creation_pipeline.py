#!/usr/bin/env python3
"""External typed creation pipeline core (#21521 slice).

One capability-scoped write path for external submitters: records are
validated against an open, versioned schema registry, carry a
submitter signature, and enter through AppendAdmission, which is
idempotent (same record id + digest replays as a no-op receipt) and
epoch-fenced (a stale writer epoch is refused, never merged).
Admitted records update WriterSet projections and emit live
notifications exactly once per admission.
"""

from __future__ import annotations

import hashlib
import hmac
import json


class PipelineError(ValueError):
    pass


class SchemaRegistry:
    """Open registry: new schema versions may be added; a version,
    once registered, is immutable. Records name (schema, version)
    explicitly; unknown or retired versions are refused."""

    def __init__(self):
        self._schemas: dict[tuple[str, int], dict] = {}
        self._retired: set[tuple[str, int]] = set()

    def register(self, name: str, version: int, fields: dict) -> None:
        key = (name, version)
        if version <= 0:
            raise PipelineError("schema version must be positive")
        if key in self._schemas:
            if self._schemas[key] != fields:
                raise PipelineError("schema version is immutable")
            return
        self._schemas[key] = dict(fields)

    def retire(self, name: str, version: int) -> None:
        self._retired.add((name, version))

    def validate(self, name: str, version: int, payload: dict) -> None:
        key = (name, version)
        if key not in self._schemas:
            raise PipelineError("unknown schema version")
        if key in self._retired:
            raise PipelineError("schema version retired")
        fields = self._schemas[key]
        for fname, ftype in fields.items():
            if fname not in payload:
                raise PipelineError(f"missing field {fname}")
            if (
                not isinstance(payload[fname], ftype)
                or isinstance(payload[fname], bool)
                and ftype is int
            ):
                raise PipelineError(f"field {fname} has wrong type")
        extra = set(payload) - set(fields)
        if extra:
            raise PipelineError(f"undeclared fields {sorted(extra)}")


def record_digest(record: dict) -> str:
    canonical = json.dumps(record, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(canonical).hexdigest()


def sign_record(key: bytes, record: dict) -> str:
    return hmac.new(key, record_digest(record).encode(), hashlib.sha256).hexdigest()


class AppendAdmission:
    """Idempotent, epoch-fenced admission gate.

    - capability scope: submitter must hold a scope covering the
      record kind; out-of-scope submissions are refused before any
      state change.
    - idempotency: re-submitting an admitted (id, digest) returns the
      original receipt with admitted=False; same id with a different
      digest is a conflict, refused.
    - epoch fencing: submissions from an epoch older than the current
      writer epoch are refused; the epoch only moves forward.
    """

    def __init__(self, registry: SchemaRegistry, submitter_keys: dict, scopes: dict):
        self.registry = registry
        self.submitter_keys = dict(submitter_keys)  # submitter -> key bytes
        self.scopes = {k: set(v) for k, v in scopes.items()}  # submitter -> kinds
        self.epoch = 0
        self._admitted: dict[str, tuple[str, dict]] = {}  # id -> (digest, receipt)
        self.projections: dict[str, dict] = {}  # WriterSet projection by id
        self.notifications: list[dict] = []

    def advance_epoch(self, epoch: int) -> None:
        if epoch <= self.epoch:
            raise PipelineError("writer epoch only moves forward")
        self.epoch = epoch

    def submit(self, submitter: str, epoch: int, record: dict, signature: str) -> dict:
        if submitter not in self.submitter_keys:
            raise PipelineError("unknown submitter")
        kind = record.get("kind")
        if kind not in self.scopes.get(submitter, set()):
            raise PipelineError("capability scope does not cover record kind")
        expected = sign_record(self.submitter_keys[submitter], record)
        if not hmac.compare_digest(expected, signature):
            raise PipelineError("bad record signature")
        if epoch < self.epoch:
            raise PipelineError("stale writer epoch fenced")
        self.registry.validate(
            record["schema"], record["schema_version"], record["payload"]
        )
        digest = record_digest(record)
        prior = self._admitted.get(record["id"])
        if prior is not None:
            if prior[0] != digest:
                raise PipelineError("record id conflict: different digest")
            return {**prior[1], "admitted": False, "replayed": True}
        receipt = {
            "id": record["id"],
            "digest": digest,
            "epoch": epoch,
            "admitted": True,
            "replayed": False,
        }
        self._admitted[record["id"]] = (digest, receipt)
        self.projections[record["id"]] = dict(record)
        self.notifications.append({"type": "created", "id": record["id"], "kind": kind})
        return receipt


def self_check() -> None:
    reg = SchemaRegistry()
    reg.register("note", 1, {"title": str, "count": int})
    pipe = AppendAdmission(reg, {"cli": b"k1"}, {"cli": {"entity"}})
    rec = {
        "id": "r1",
        "kind": "entity",
        "schema": "note",
        "schema_version": 1,
        "payload": {"title": "hi", "count": 2},
    }
    sig = sign_record(b"k1", rec)
    assert pipe.submit("cli", 0, rec, sig)["admitted"] is True
    assert pipe.submit("cli", 0, rec, sig)["replayed"] is True
    assert len(pipe.notifications) == 1
    pipe.advance_epoch(3)
    rec2 = {**rec, "id": "r2"}
    try:
        pipe.submit("cli", 1, rec2, sign_record(b"k1", rec2))
        raise AssertionError("stale epoch admitted")
    except PipelineError:
        pass
    print("graph_creation_pipeline self-check ok")


if __name__ == "__main__":
    self_check()
