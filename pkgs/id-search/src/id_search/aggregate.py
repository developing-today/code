"""Multi-venue aggregation: ID + Atlas + graph + own/additional/peer graphs.

Hits from every venue are deduped by id, fused with Reciprocal Rank Fusion
(RRF), and adjusted by ubiquitous-term dampening: a query term that appears
in (nearly) every hit — "license" on every repo — contributes almost
nothing, while a discriminative term (a topic, a player) keeps its weight.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass, field
from typing import Any, Iterable, Mapping

VENUES = ("id", "atlas", "graph", "own_graph", "additional_graph", "peer_graph")
_VENUE_ALIASES = {
    "own": "own_graph",
    "additional": "additional_graph",
    "peer": "peer_graph",
}
_TOKEN_RE = re.compile(r"[a-z0-9]+")


def normalize_venue(name: str) -> str:
    venue = _VENUE_ALIASES.get(name.strip().lower(), name.strip().lower())
    if venue not in VENUES:
        raise ValueError(f"unknown venue {name!r}; expected one of {VENUES}")
    return venue


def tokens(text: str) -> list[str]:
    return _TOKEN_RE.findall(text.lower())


@dataclass
class Hit:
    id: str
    title: str = ""
    text: str = ""
    venue: str = "id"
    rank: int = 1  # 1-based rank within its venue
    score: float = 0.0  # venue-native score, kept for provenance
    metadata: dict[str, Any] = field(default_factory=dict)

    def __post_init__(self) -> None:
        self.venue = normalize_venue(self.venue)
        if self.rank < 1:
            raise ValueError("rank is 1-based")

    @classmethod
    def from_dict(cls, data: Mapping[str, Any], venue: str, rank: int) -> "Hit":
        return cls(
            id=str(data["id"]),
            title=str(data.get("title", "")),
            text=str(data.get("text", "")),
            venue=venue,
            rank=int(data.get("rank", rank)),
            score=float(data.get("score", 0.0)),
            metadata=dict(data.get("metadata", {})),
        )

    def term_set(self) -> set[str]:
        return set(tokens(f"{self.title} {self.text}"))


@dataclass
class AggregatedHit:
    id: str
    title: str
    score: float  # final fused + dampened score
    rrf_score: float
    venues: list[str]
    ranks: dict[str, int]  # best rank per venue
    hits: list[Hit] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "title": self.title,
            "score": self.score,
            "rrf_score": self.rrf_score,
            "venues": self.venues,
            "ranks": self.ranks,
        }


def term_weights(
    query: str, hits: Iterable[Hit], *, ubiquitous_at: float = 0.5
) -> dict[str, float]:
    """Per-query-term weight in [0, 1]; ubiquitous terms are dampened toward 0.

    weight = log(1 + N/(1+df)) / log(1 + N/2), then terms present in at
    least ``ubiquitous_at`` of hits are multiplied by a further 0.1.
    """
    hit_list = list(hits)
    n = len(hit_list)
    weights: dict[str, float] = {}
    if n == 0:
        return {t: 1.0 for t in tokens(query)}
    denom = math.log(1 + n / 2) or 1.0
    term_sets = [h.term_set() for h in hit_list]
    for term in dict.fromkeys(tokens(query)):
        df = sum(term in s for s in term_sets)
        weight = math.log(1 + n / (1 + df)) / denom
        if df / n >= ubiquitous_at:
            weight *= 0.1  # everywhere == tells you nothing (e.g. "license")
        weights[term] = weight
    return weights


def aggregate(
    results_by_venue: Mapping[str, Iterable[Hit | Mapping[str, Any]]],
    query: str = "",
    *,
    k: int = 60,
    limit: int | None = None,
) -> list[AggregatedHit]:
    """Dedupe across venues, fuse with RRF, apply ubiquitous-term dampening."""
    by_id: dict[str, AggregatedHit] = {}
    all_hits: list[Hit] = []
    for venue_name, results in results_by_venue.items():
        venue = normalize_venue(venue_name)
        for i, raw in enumerate(results, start=1):
            hit = raw if isinstance(raw, Hit) else Hit.from_dict(raw, venue, i)
            all_hits.append(hit)
            agg = by_id.get(hit.id)
            if agg is None:
                agg = by_id[hit.id] = AggregatedHit(hit.id, hit.title, 0.0, 0.0, [], {})
            if not agg.title and hit.title:
                agg.title = hit.title
            # One RRF contribution per venue (best rank there), not per duplicate.
            if venue not in agg.ranks or hit.rank < agg.ranks[venue]:
                if venue in agg.ranks:
                    agg.rrf_score -= 1.0 / (k + agg.ranks[venue])
                agg.ranks[venue] = hit.rank
                agg.rrf_score += 1.0 / (k + hit.rank)
            if venue not in agg.venues:
                agg.venues.append(venue)
            agg.hits.append(hit)

    weights = term_weights(query, all_hits) if query else {}
    for agg in by_id.values():
        matched = set()
        for hit in agg.hits:
            matched |= hit.term_set()
        boost = sum(w for term, w in weights.items() if term in matched)
        agg.score = agg.rrf_score * (1.0 + boost)
        agg.venues.sort(key=VENUES.index)
    ranked = sorted(by_id.values(), key=lambda a: (-a.score, a.id))
    return ranked[:limit] if limit is not None else ranked
