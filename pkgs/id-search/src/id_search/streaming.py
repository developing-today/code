"""Streaming search endpoint core (#37553): streaming is the default.

Events arrive as venues/layers complete — local, global, personal, final —
so the client stack animates items up instead of reloading. SSE framing;
any transport that can iterate strings can serve it.
"""

from __future__ import annotations

import json
from typing import Any, Callable, Iterable, Iterator


def sse(event: str, data: Any) -> str:
    return f"event: {event}\ndata: {json.dumps(data, separators=(',', ':'))}\n\n"


def stream_search(stages: Iterable[tuple[str, Callable[[], Any]]]) -> Iterator[str]:
    """Yield SSE per stage as it completes; a failing stage errors in-band
    and later stages still run (partial results beat a dead page)."""
    yield sse("start", {"streaming": True})
    for name, fn in stages:
        try:
            yield sse(name, fn())
        except Exception as exc:  # noqa: BLE001 - in-band by design
            yield sse("error", {"stage": name, "error": str(exc)})
    yield sse("final", {"done": True})
