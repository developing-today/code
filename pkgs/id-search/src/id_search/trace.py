"""Search trace: stored sink + embedded sink.

Every search emits one trace to both sinks: a stored sink (JSONL file and/or
content-addressed artifact) for later audit, and an embedded sink that
attaches the trace (plus a small deterministic embedding of the query) into
the result payload itself.
"""

from __future__ import annotations

import hashlib
import json
import math
import time
import uuid
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from .aggregate import tokens


def embed_text(text: str, dim: int = 64) -> list[float]:
    """Deterministic hashing-trick embedding (no model, no network)."""
    vec = [0.0] * dim
    for token in tokens(text):
        digest = hashlib.sha256(token.encode()).digest()
        vec[int.from_bytes(digest[:4], "little") % dim] += (
            1.0 if digest[4] % 2 else -1.0
        )
    norm = math.sqrt(sum(v * v for v in vec)) or 1.0
    return [round(v / norm, 6) for v in vec]


@dataclass
class SearchTrace:
    query: str
    venues: list[str] = field(default_factory=list)
    hit_ids: list[str] = field(default_factory=list)
    requestor_id: str = "anonymous"
    primary_tz: str | None = None
    luna_enabled: bool = False
    duration_ms: float | None = None
    trace_id: str = field(default_factory=lambda: uuid.uuid4().hex)
    created_at: float = field(default_factory=time.time)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


class StoredTraceSink:
    """Append traces to a JSONL file; optionally also content-address them."""

    def __init__(self, path: str | Path | None = None, artifact_store: Any = None):
        if path is None and artifact_store is None:
            raise ValueError("stored sink needs a path and/or an artifact store")
        self.path = Path(path) if path else None
        self.artifact_store = artifact_store
        if self.path:
            self.path.parent.mkdir(parents=True, exist_ok=True)

    def emit(self, trace: SearchTrace) -> dict[str, Any]:
        record = trace.to_dict()
        ref: dict[str, Any] = {}
        if self.path:
            with self.path.open("a") as fh:
                fh.write(json.dumps(record, sort_keys=True) + "\n")
            ref["path"] = str(self.path)
        if self.artifact_store is not None:
            ref["artifact_id"] = self.artifact_store.put(record)
        return ref

    def read_all(self) -> list[dict[str, Any]]:
        if not self.path or not self.path.exists():
            return []
        return [
            json.loads(line)
            for line in self.path.read_text().splitlines()
            if line.strip()
        ]


class EmbeddedTraceSink:
    """Embed the trace into the result payload under ``_trace``."""

    def __init__(self, dim: int = 64):
        self.dim = dim

    def emit(self, trace: SearchTrace, payload: dict[str, Any]) -> dict[str, Any]:
        payload["_trace"] = {
            **trace.to_dict(),
            "query_embedding": embed_text(trace.query, self.dim),
        }
        return payload
