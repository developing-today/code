#!/usr/bin/env python3
"""TigerBeetle cluster provisioning gates (code#2292 slice).

Pure core of the provisioning scope: the pairwise RTT mesh is a
pre-format gate (>=24h window, slowest p95 within the vendor's
few-milliseconds guidance), the shape is fixed at 6 replicas
(2 per site x 3 providers, dedicated disk/NVMe, Linux >= 5.6), and
production format stays gated on the topology review round plus the
currency synthesis -- a rehearsal never commits it by itself.  VM
provisioning and the rehearsal stay with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass
from itertools import combinations

REPLICAS = 6
SITES = 3
PROVIDERS = 3
MIN_WINDOW_HOURS = 24.0
DEFAULT_MAX_P95_MS = 10.0


@dataclass(frozen=True)
class Measurement:
    site_a: str
    site_b: str
    p50_ms: float
    p95_ms: float
    p99_ms: float
    window_hours: float

    def __post_init__(self) -> None:
        if self.site_a == self.site_b:
            raise ValueError("measurement pair needs two sites")
        if not 0 <= self.p50_ms <= self.p95_ms <= self.p99_ms:
            raise ValueError("percentiles must satisfy p50 <= p95 <= p99")
        if self.window_hours < 0:
            raise ValueError("negative measurement window")


@dataclass(frozen=True)
class Replica:
    site: str
    provider: str
    dedicated_disk: bool = True
    nvme: bool = True
    ecc: bool = True
    linux: tuple[int, int] = (6, 1)


def rtt_gate(
    sites: list[str],
    measurements: list[Measurement],
    max_p95_ms: float = DEFAULT_MAX_P95_MS,
) -> dict:
    problems: list[str] = []
    by_pair = {frozenset((m.site_a, m.site_b)): m for m in measurements}
    if len(by_pair) != len(measurements):
        problems.append("duplicate site pair in mesh")
    slowest: float | None = None
    for a, b in combinations(sorted(set(sites)), 2):
        measurement = by_pair.get(frozenset((a, b)))
        if measurement is None:
            problems.append(f"missing RTT pair {a} <-> {b}")
            continue
        if measurement.window_hours < MIN_WINDOW_HOURS:
            problems.append(f"{a} <-> {b}: window {measurement.window_hours}h < 24h")
        slowest = max(slowest or 0.0, measurement.p95_ms)
        if measurement.p95_ms > max_p95_ms:
            problems.append(
                f"{a} <-> {b}: p95 {measurement.p95_ms}ms exceeds "
                f"{max_p95_ms}ms; re-pick regions before format"
            )
    return {"pass": not problems, "problems": problems, "slowest_p95_ms": slowest}


def placement_problems(replicas: list[Replica]) -> list[str]:
    problems: list[str] = []
    if len(replicas) != REPLICAS:
        problems.append(f"cluster size is fixed at format: need 6, got {len(replicas)}")
    sites: dict[str, int] = {}
    providers: set[str] = set()
    for replica in replicas:
        sites[replica.site] = sites.get(replica.site, 0) + 1
        providers.add(replica.provider)
        if not replica.dedicated_disk or not replica.nvme:
            problems.append(f"{replica.site}: dedicated local NVMe disk required")
        if replica.linux < (5, 6):
            problems.append(f"{replica.site}: Linux >= 5.6 required")
    if len(sites) != SITES or any(count != 2 for count in sites.values()):
        problems.append("shape is 2 replicas per site x 3 sites")
    if len(providers) != PROVIDERS:
        problems.append("shape spans 3 cloud providers")
    return problems


def format_gate(
    sites: list[str],
    measurements: list[Measurement],
    replicas: list[Replica],
    review_done: bool,
    synthesis_confirmed: bool,
    production: bool,
) -> dict:
    problems = rtt_gate(sites, measurements)["problems"]
    problems += placement_problems(replicas)
    if production and not review_done:
        problems.append("production format gated on the topology review round")
    if production and not synthesis_confirmed:
        problems.append("production format gated on the currency synthesis")
    return {"allowed": not problems, "problems": problems}


def replacement_plan(replica_count: int, alive: int) -> dict:
    """Dead-replica replacement: quorum first, balances verified last."""
    if replica_count <= 0 or not 0 <= alive <= replica_count:
        raise ValueError("alive must be within the replica count")
    quorum = replica_count // 2 + 1
    if alive < quorum:
        return {
            "allowed": False,
            "quorum": quorum,
            "reason": f"{alive} alive is below quorum {quorum}; restore first",
            "steps": [],
        }
    return {
        "allowed": True,
        "quorum": quorum,
        "steps": [
            "record balances and cluster health",
            "stop the dead replica and fence its disk",
            "provision replacement with a fresh dedicated disk",
            "join replacement and wait for full availability",
            "verify balances intact before declaring done",
        ],
    }


def _self_check() -> None:
    sites = ["a", "b", "c"]
    mesh = [Measurement(a, b, 1.0, 2.0, 3.0, 24.0) for a, b in combinations(sites, 2)]
    replicas = [
        Replica(site, provider)
        for site, provider in [
            ("a", "p1"),
            ("a", "p1"),
            ("b", "p2"),
            ("b", "p2"),
            ("c", "p3"),
            ("c", "p3"),
        ]
    ]
    rehearsal = format_gate(sites, mesh, replicas, False, False, production=False)
    assert rehearsal["allowed"], rehearsal
    production = format_gate(sites, mesh, replicas, False, False, production=True)
    assert not production["allowed"], production
    print("tigerbeetle_cluster_gate self-check ok")


if __name__ == "__main__":
    _self_check()
