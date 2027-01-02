"""Global cache + per-user personalization layers (#37553).

A person's query is cached *globally* (same global result for everyone);
personalization is a separate layer applied on top, cached per user, and
reused for that user. Personalization is not secret: it may differ per
user, and usage feeds back into the global system aggregated into
patterns/weights/defaults that influence ranking *before* the user's own
personalization. Pipeline:

  preprocess(global rules) + preprocess(user additions)
    -> global rerank (sees both) -> personalized rerank (final)

Default-public activity: clicks, views, interactions, playtime, scores,
replays are recorded public unless explicitly marked private; private
events still personalize for their owner but never enter global weights.
"""

from __future__ import annotations

import hashlib
import math
import time
from collections import defaultdict
from dataclasses import dataclass, field
from typing import Any, Callable, Iterable, Mapping

ACTIVITY_KINDS = (
    "click",
    "view",
    "interaction",
    "playtime",
    "score",
    "replay",
    "search",
    "app_open",
)
_KIND_WEIGHT = {
    "click": 1.0,
    "view": 0.3,
    "interaction": 0.6,
    "playtime": 0.8,
    "score": 0.5,
    "replay": 0.7,
    "search": 0.2,
    "app_open": 0.4,
}


@dataclass
class Activity:
    user_id: str
    item_id: str
    kind: str
    value: float = 1.0  # seconds played, score, count...
    ts: float = field(default_factory=time.time)
    visibility: str = "public"  # default public; "private" opts out of global

    def __post_init__(self) -> None:
        if self.kind not in ACTIVITY_KINDS:
            raise ValueError(f"unknown activity kind {self.kind!r}")


class ActivityLog:
    def __init__(self) -> None:
        self.events: list[Activity] = []

    def record(self, user_id: str, item_id: str, kind: str, **kw: Any) -> Activity:
        ev = Activity(user_id, item_id, kind, **kw)
        self.events.append(ev)
        return ev

    def public(self) -> list[Activity]:
        return [e for e in self.events if e.visibility == "public"]

    def for_user(self, user_id: str) -> list[Activity]:
        return [e for e in self.events if e.user_id == user_id]


def _decayed(
    events: Iterable[Activity], now: float, half_life_s: float
) -> dict[str, float]:
    out: dict[str, float] = defaultdict(float)
    for e in events:
        age = max(0.0, now - e.ts)
        out[e.item_id] += (
            _KIND_WEIGHT[e.kind]
            * math.log1p(max(e.value, 0.0))
            * 0.5 ** (age / half_life_s)
        )
    return dict(out)


class GlobalWeights:
    """Aggregated public usage -> global ranking weights/defaults."""

    def __init__(self, log: ActivityLog, *, half_life_s: float = 30 * 86400) -> None:
        self.log, self.half_life_s, self.version = log, half_life_s, 0
        self.weights: dict[str, float] = {}

    def rebuild(self, now: float | None = None) -> dict[str, float]:
        raw = _decayed(self.log.public(), now or time.time(), self.half_life_s)
        peak = max(raw.values(), default=1.0) or 1.0
        self.weights = {k: v / peak for k, v in raw.items()}  # normalized 0..1
        self.version += 1
        return self.weights


def _norm_query(q: str) -> str:
    return " ".join(q.lower().split())


class LayeredCache:
    """Global query cache shared by all; personal layer cached per user."""

    def __init__(self) -> None:
        self.global_cache: dict[str, list[dict[str, Any]]] = {}
        self.personal_cache: dict[str, list[dict[str, Any]]] = {}

    @staticmethod
    def global_key(query: str, weights_version: int) -> str:
        return hashlib.sha256(
            f"{_norm_query(query)}|{weights_version}".encode()
        ).hexdigest()

    def get_global(self, query: str, weights_version: int) -> list[dict] | None:
        return self.global_cache.get(self.global_key(query, weights_version))

    def put_global(self, query: str, weights_version: int, hits: list[dict]) -> None:
        self.global_cache[self.global_key(query, weights_version)] = hits

    def get_personal(
        self, user_id: str, query: str, weights_version: int
    ) -> list[dict] | None:
        return self.personal_cache.get(
            f"{user_id}|{self.global_key(query, weights_version)}"
        )

    def put_personal(
        self, user_id: str, query: str, weights_version: int, hits: list[dict]
    ) -> None:
        self.personal_cache[f"{user_id}|{self.global_key(query, weights_version)}"] = (
            hits
        )


def history_boosts(
    log: ActivityLog,
    user_id: str,
    *,
    now: float | None = None,
    previous_result_ids: Iterable[str] = (),
) -> dict[str, float]:
    """Slight post-process boosts: prior searches, their results, clicks."""
    boosts = {
        k: 0.05 * v
        for k, v in _decayed(
            log.for_user(user_id), now or time.time(), 7 * 86400
        ).items()
    }
    for item_id in previous_result_ids:  # seen in a previous search
        boosts[item_id] = boosts.get(item_id, 0.0) + 0.01
    return boosts


def apply_boosts(
    hits: list[dict[str, Any]],
    boosts: Mapping[str, float],
    *,
    scale: float = 1.0,
    provenance: str = "boost",
) -> list[dict[str, Any]]:
    out = []
    for h in hits:
        h = dict(h)
        b = boosts.get(h["id"], 0.0) * scale
        if b:
            h["score"] = h.get("score", 0.0) + b
            h["provenance"] = [*h.get("provenance", []), provenance]
        out.append(h)
    return sorted(out, key=lambda h: (-h.get("score", 0.0), h["id"]))


@dataclass
class PersonalPipeline:
    """Global preprocess + user additions -> global rerank -> personal rerank."""

    global_preprocess: Callable[[str], str] | None = None
    user_preprocess: Callable[[str, str], str] | None = (
        None  # (query, user) -> additions
    )
    global_rerank: Callable[[list[dict], str], list[dict]] | None = None
    personal_rerank: Callable[[list[dict], str, str], list[dict]] | None = None

    def run(
        self,
        query: str,
        user_id: str,
        fetch_global: Callable[[str], list[dict[str, Any]]],
        *,
        log: ActivityLog,
        weights: GlobalWeights,
        cache: LayeredCache,
        previous_result_ids: Iterable[str] = (),
    ) -> dict[str, Any]:
        cached = cache.get_personal(user_id, query, weights.version)
        if cached is not None:
            return {"hits": cached, "cache": "personal", "query": query}
        gq = self.global_preprocess(query) if self.global_preprocess else query
        additions = self.user_preprocess(query, user_id) if self.user_preprocess else ""
        effective = f"{gq} {additions}".strip()  # global rerank sees both
        hits = cache.get_global(effective, weights.version)
        cache_state = "global"
        if hits is None:
            hits = fetch_global(effective)
            hits = apply_boosts(
                hits, weights.weights, scale=0.02, provenance="global-usage"
            )
            if self.global_rerank:
                hits = self.global_rerank(hits, effective)
            cache.put_global(effective, weights.version, hits)
            cache_state = "miss"
        # Personal layer: distinct, on top of (never inside) the global cache.
        personal = apply_boosts(
            [dict(h) for h in hits],
            history_boosts(log, user_id, previous_result_ids=previous_result_ids),
            provenance="personal-history",
        )
        if self.personal_rerank:
            personal = self.personal_rerank(personal, effective, user_id)
        cache.put_personal(user_id, query, weights.version, personal)
        return {
            "hits": personal,
            "cache": cache_state,
            "query": query,
            "effective_query": effective,
            "user_additions": additions,
        }
