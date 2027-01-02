"""Colab batch queue: auto-queued, held, manual-release only.

Items are auto-enqueued into an open batch; when it fills (or on demand) the
batch seals into ``held``. Nothing runs until a human explicitly releases it
(``release(..., manual=True)``). The queue stores job payloads / artifact
*references* only — artifact bytes live in the independent ArtifactStore.
"""

from __future__ import annotations

import itertools
import time
from dataclasses import dataclass, field
from typing import Any


@dataclass
class Batch:
    id: str
    items: list[Any] = field(default_factory=list)
    state: str = "open"  # open|held|released|completed|failed
    created_at: float = field(default_factory=time.time)
    released_at: float | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "state": self.state,
            "size": len(self.items),
            "items": self.items,
            "created_at": self.created_at,
            "released_at": self.released_at,
        }


class HeldError(RuntimeError):
    """Raised on any attempt to run/release a batch without manual release."""


class ColabBatchQueue:
    def __init__(self, batch_size: int = 32):
        if batch_size < 1:
            raise ValueError("batch_size must be >= 1")
        self.batch_size = batch_size
        self._counter = itertools.count(1)
        self._batches: dict[str, Batch] = {}
        self._open: Batch | None = None

    def _new_batch(self) -> Batch:
        batch = Batch(id=f"colab-{next(self._counter):06d}")
        self._batches[batch.id] = batch
        self._open = batch
        return batch

    def auto_enqueue(self, item: Any) -> Batch:
        """Append to the open batch, sealing it to ``held`` once full.

        Returns the batch the item landed in (state ``open`` or ``held``).
        Auto-queueing never releases anything.
        """
        batch = self._open or self._new_batch()
        batch.items.append(item)
        if len(batch.items) >= self.batch_size:
            batch.state = "held"
            self._open = None
        return batch

    def seal(self) -> Batch | None:
        """Seal the current open batch into ``held`` (still not released)."""
        if self._open is None:
            return None
        batch, self._open = self._open, None
        batch.state = "held"
        return batch

    def get(self, batch_id: str) -> Batch:
        return self._batches[batch_id]

    def batches(self, state: str | None = None) -> list[Batch]:
        return [b for b in self._batches.values() if state is None or b.state == state]

    def release(self, batch_id: str, *, manual: bool = False) -> Batch:
        """Release a held batch for Colab execution. Manual action required."""
        if not manual:
            raise HeldError(f"batch {batch_id} is held: manual release required")
        batch = self.get(batch_id)
        if batch.state == "open":
            self.seal()
        if batch.state != "held":
            raise HeldError(f"batch {batch_id} is {batch.state}, not held")
        batch.state = "released"
        batch.released_at = time.time()
        return batch

    def complete(self, batch_id: str, *, ok: bool = True) -> Batch:
        batch = self.get(batch_id)
        if batch.state != "released":
            raise HeldError(f"batch {batch_id} is {batch.state}, not released")
        batch.state = "completed" if ok else "failed"
        return batch

    def clear(self) -> None:
        """Drop queue state. Artifacts in the ArtifactStore are unaffected."""
        self._batches.clear()
        self._open = None
