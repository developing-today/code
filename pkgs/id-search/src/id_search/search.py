"""Orchestrator: venues -> (opt-in Luna) -> aggregate -> trace sinks."""

from __future__ import annotations

import time
from typing import Any, Callable, Iterable, Mapping

from .aggregate import Hit, aggregate, normalize_venue
from .luna import LunaHooks
from .requestor import RequestorCache, RequestorContext
from .trace import EmbeddedTraceSink, SearchTrace, StoredTraceSink

VenueSource = (
    Iterable[Hit | Mapping[str, Any]]
    | Callable[[str], Iterable[Hit | Mapping[str, Any]]]
)


def search(
    query: str,
    venues: Mapping[str, VenueSource],
    *,
    requestor: RequestorContext | None = None,
    cache: RequestorCache | None = None,
    luna: LunaHooks | None = None,
    stored_sink: StoredTraceSink | None = None,
    embedded_sink: EmbeddedTraceSink | None = None,
    limit: int | None = None,
) -> dict[str, Any]:
    """Run a multi-venue search and return hits + attached context + trace.

    Venue values may be hit lists or callables taking the (possibly
    Luna-preprocessed) query. Luna hooks run only if ``luna.enabled``.
    """
    started = time.perf_counter()
    requestor = requestor or RequestorContext()
    luna = luna or LunaHooks()
    effective_query = luna.apply_preprocess(query, requestor)

    results: dict[str, list] = {}
    for name, source in venues.items():
        venue = normalize_venue(name)
        results[venue] = list(source(effective_query) if callable(source) else source)

    hits = aggregate(results, effective_query, limit=limit)
    hits = luna.apply_rerank(hits, effective_query, requestor)

    trace = SearchTrace(
        query=effective_query,
        venues=sorted(results),
        hit_ids=[h.id for h in hits],
        requestor_id=requestor.requestor_id,
        primary_tz=requestor.primary_tz,
        luna_enabled=luna.enabled,
        duration_ms=round((time.perf_counter() - started) * 1000, 3),
    )
    payload = requestor.attach(
        {
            "query": query,
            "effective_query": effective_query,
            "hits": [h.to_dict() for h in hits],
            "trace_id": trace.trace_id,
        }
    )
    if stored_sink is not None:
        payload["trace_ref"] = stored_sink.emit(trace)
    (embedded_sink or EmbeddedTraceSink()).emit(trace, payload)
    if cache is not None:
        cache.record(requestor.requestor_id, "searches")
        cache.record(requestor.requestor_id, "hits", len(hits))
    return payload
