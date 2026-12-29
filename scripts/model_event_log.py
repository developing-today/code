#!/usr/bin/env python3
"""Append-only model-data event log core (developing-today/code#1248 slice).

Pure core for the workbook-free pipeline: measurement/price events are
INSERT-only with full provenance, "current" is a view (newest per
model x effort x benchmark x benchmark version), notes attach as data and
are never collapsed, and pricing is dimensional over context bands. The
Supabase storage and agent interpretation pass remain on #1248.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import datetime

SOURCE_KINDS = ("aa", "modelsdev", "firstparty", "thirdparty", "probe", "provider-doc")
NOTE_KINDS = ("firstparty-claim", "thirdparty-report", "agent-observation")


@dataclass(frozen=True)
class MeasurementEvent:
    event_id: str
    model: str
    effort: str
    benchmark: str
    benchmark_version: str
    value: float
    source_kind: str
    source_url: str
    source_date: str
    ingested_at: datetime


@dataclass(frozen=True)
class Note:
    model: str
    kind: str
    text: str
    dated: str
    batch_id: str = ""


@dataclass(frozen=True)
class PriceBand:
    model: str
    context_min: int
    context_max: int | None  # None = unbounded above
    input_usd_per_mtok: float
    output_usd_per_mtok: float


def validate_event(event: MeasurementEvent) -> list[str]:
    problems: list[str] = []
    if not event.event_id.strip():
        problems.append("event_id is required")
    if event.source_kind not in SOURCE_KINDS:
        problems.append(f"unknown source kind: {event.source_kind!r}")
    if not event.source_url.strip():
        problems.append("source_url is required (provenance)")
    if not event.source_date.strip():
        problems.append("source_date is required (provenance)")
    for name in ("model", "effort", "benchmark", "benchmark_version"):
        if not getattr(event, name).strip():
            problems.append(f"{name} is required")
    return problems


@dataclass
class EventLog:
    """Insert-only: re-appending an id is refused, never an update."""

    _events: dict[str, MeasurementEvent] = field(default_factory=dict)
    _notes: list[Note] = field(default_factory=list)

    def append(self, event: MeasurementEvent) -> None:
        problems = validate_event(event)
        if problems:
            raise ValueError("; ".join(problems))
        existing = self._events.get(event.event_id)
        if existing is not None:
            if existing == event:
                return  # idempotent re-ingest of the identical event
            raise ValueError(
                f"event {event.event_id!r} already exists with different "
                "content: the log is append-only, corrections are new events"
            )
        self._events[event.event_id] = event

    def current_view(self) -> dict[tuple[str, str, str, str], MeasurementEvent]:
        """Newest ingested event per (model, effort, benchmark, version)."""
        view: dict[tuple[str, str, str, str], MeasurementEvent] = {}
        for event in self._events.values():
            key = (event.model, event.effort, event.benchmark, event.benchmark_version)
            current = view.get(key)
            if current is None or event.ingested_at > current.ingested_at:
                view[key] = event
        return view

    def history(self, model: str, benchmark: str) -> list[MeasurementEvent]:
        """Full comparable history for a model/benchmark, oldest first."""
        return sorted(
            (
                e
                for e in self._events.values()
                if e.model == model and e.benchmark == benchmark
            ),
            key=lambda e: e.ingested_at,
        )

    def add_note(self, note: Note) -> None:
        if note.kind not in NOTE_KINDS:
            raise ValueError(f"unknown note kind: {note.kind!r}")
        if not note.text.strip() or not note.dated.strip():
            raise ValueError("notes require text and a date")
        self._notes.append(note)

    def notes_for(self, model: str) -> list[Note]:
        """All notes for a model, in arrival order; never collapsed."""
        return [n for n in self._notes if n.model == model]


def price_for(
    bands: list[PriceBand], model: str, context_tokens: int
) -> PriceBand | None:
    """The band covering a context size; overlapping bands are a data error."""
    matches = [
        b
        for b in bands
        if b.model == model
        and b.context_min <= context_tokens
        and (b.context_max is None or context_tokens <= b.context_max)
    ]
    if len(matches) > 1:
        raise ValueError(
            f"overlapping price bands for {model!r} at {context_tokens} tokens"
        )
    return matches[0] if matches else None
