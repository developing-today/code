"""Requestor context: attach-all sources, one primary by preference order.

Every known source is attached verbatim (profile, browser, IP geo) so nothing
is lost; the *primary* tz/location is picked by preference:

    profile tz/location  >  browser tz  >  IP geo (country/tz/state/city)

Also: cached requestor metadata (TTL) plus metrics / leaderboard counters.
"""

from __future__ import annotations

import time
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from typing import Any, Callable


@dataclass(frozen=True)
class RequestorContext:
    requestor_id: str = "anonymous"
    profile: dict[str, Any] = field(default_factory=dict)  # {tz, location, ...}
    browser: dict[str, Any] = field(default_factory=dict)  # {tz, ...}
    ip_geo: dict[str, Any] = field(default_factory=dict)  # {country, tz, state, city}

    @property
    def primary_tz(self) -> str | None:
        return self.profile.get("tz") or self.browser.get("tz") or self.ip_geo.get("tz")

    @property
    def primary_tz_source(self) -> str | None:
        for name, src in (
            ("profile", self.profile),
            ("browser", self.browser),
            ("ip_geo", self.ip_geo),
        ):
            if src.get("tz"):
                return name
        return None

    @property
    def primary_location(self) -> str | None:
        if self.profile.get("location"):
            return str(self.profile["location"])
        parts = [self.ip_geo.get(k) for k in ("city", "state", "country")]
        joined = ", ".join(str(p) for p in parts if p)
        return joined or None

    @property
    def primary_location_source(self) -> str | None:
        if self.profile.get("location"):
            return "profile"
        if any(self.ip_geo.get(k) for k in ("city", "state", "country")):
            return "ip_geo"
        return None

    def attach(self, payload: dict[str, Any] | None = None) -> dict[str, Any]:
        """Return payload with ALL sources attached plus the chosen primary."""
        out = dict(payload or {})
        out["requestor"] = {
            "id": self.requestor_id,
            "profile": dict(self.profile),
            "browser": dict(self.browser),
            "ip_geo": dict(self.ip_geo),
            "primary": {
                "tz": self.primary_tz,
                "tz_source": self.primary_tz_source,
                "location": self.primary_location,
                "location_source": self.primary_location_source,
            },
        }
        return out

    @classmethod
    def from_sources(
        cls, requestor_id: str = "anonymous", *, profile=None, browser=None, ip_geo=None
    ) -> "RequestorContext":
        return cls(
            requestor_id, dict(profile or {}), dict(browser or {}), dict(ip_geo or {})
        )


class RequestorCache:
    """TTL cache of requestor metadata + per-requestor metric counters.

    ``clock`` is injectable for tests. Leaderboards rank requestors by any
    recorded counter (searches, hits, embeds, ...), ties broken by id.
    """

    def __init__(
        self, ttl_seconds: float = 300.0, clock: Callable[[], float] = time.monotonic
    ):
        self.ttl = ttl_seconds
        self._clock = clock
        self._meta: dict[str, tuple[float, Any]] = {}
        self._metrics: dict[str, Counter] = defaultdict(Counter)

    # -- cached metadata -------------------------------------------------
    def get_metadata(
        self, requestor_id: str, loader: Callable[[str], Any] | None = None
    ) -> Any:
        entry = self._meta.get(requestor_id)
        if entry is not None and self._clock() - entry[0] < self.ttl:
            return entry[1]
        if loader is None:
            return None
        value = loader(requestor_id)
        self._meta[requestor_id] = (self._clock(), value)
        return value

    def put_metadata(self, requestor_id: str, value: Any) -> None:
        self._meta[requestor_id] = (self._clock(), value)

    def invalidate(self, requestor_id: str | None = None) -> None:
        if requestor_id is None:
            self._meta.clear()
        else:
            self._meta.pop(requestor_id, None)

    # -- metrics / leaderboard -------------------------------------------
    def record(
        self, requestor_id: str, metric: str = "searches", amount: float = 1
    ) -> float:
        self._metrics[requestor_id][metric] += amount
        return self._metrics[requestor_id][metric]

    def metrics(self, requestor_id: str) -> dict[str, float]:
        return dict(self._metrics.get(requestor_id, {}))

    def leaderboard(
        self, metric: str = "searches", limit: int = 10
    ) -> list[dict[str, Any]]:
        rows = [(rid, c[metric]) for rid, c in self._metrics.items() if c.get(metric)]
        rows.sort(key=lambda r: (-r[1], r[0]))
        return [
            {"requestor_id": rid, metric: value, "rank": i + 1}
            for i, (rid, value) in enumerate(rows[:limit])
        ]
