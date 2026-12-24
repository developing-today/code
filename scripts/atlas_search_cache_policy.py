#!/usr/bin/env python3
"""Atlas search cache / fan-out / flag-contract policy core (#9092).

Cache policy: results are cached until the corpus changes; on
corpus change, cached results may serve for a short specified
staleness window unless the caller passes a real-time requirement
or a cache-disable flag (first-class in CLI, protocol, Worker).
Flag contract: every advertised flag either works or is removed.
Fan-out: shard queries are parallel but bounded by the platform
subrequest limit.  Shard configuration wins only at equal-or-
better recall@10 with lower latency.  Pure decision core; the
Workers fan-out and benchmark programme stay with the umbrella.
"""

from __future__ import annotations

STALENESS_WINDOW_S = 300
SUBREQUEST_LIMIT = 1000  # Workers Paid, per invocation


def cache_decision(
    *,
    cached_corpus: str,
    current_corpus: str,
    corpus_changed_at: int,
    now: int,
    realtime: bool = False,
    no_cache: bool = False,
    window_s: int = STALENESS_WINDOW_S,
) -> str:
    """Returns 'serve', 'serve-stale', or 'recompute'."""
    if no_cache or realtime:
        return "recompute"
    if cached_corpus == current_corpus:
        return "serve"
    if now < corpus_changed_at:
        return "recompute"  # clock skew: never serve on a guess
    if now - corpus_changed_at <= window_s:
        return "serve-stale"
    return "recompute"


def flag_contract(advertised, implemented, retired) -> list:
    """Every advertised flag either works or is formally retired;
    accepted-but-unimplemented is the defect this names."""
    findings = []
    for flag in sorted(set(advertised)):
        if flag in implemented and flag in retired:
            findings.append(f"{flag}: both implemented and retired")
        elif flag not in implemented and flag not in retired:
            findings.append(f"{flag}: advertised but unimplemented and unretired")
    for flag in sorted(set(retired) - set(advertised)):
        findings.append(f"{flag}: retired but never advertised")
    return findings


def fanout_plan(
    shard_count: int, subrequests_per_shard: int = 1, limit: int = SUBREQUEST_LIMIT
) -> dict:
    """Parallel shard queries, chained via queues past the limit."""
    if shard_count < 1 or subrequests_per_shard < 1:
        raise ValueError("shard_count and subrequests_per_shard must be >= 1")
    per_invocation = max(1, limit // subrequests_per_shard)
    waves = -(-shard_count // per_invocation)
    return {
        "shards": shard_count,
        "per_invocation": min(per_invocation, shard_count),
        "waves": waves,
        "chained": waves > 1,
    }


def shard_winner(candidate: dict, incumbent: dict):
    """A shard configuration wins only at equal-or-better recall@10
    and strictly lower p95; unmeasured runs never win."""
    for cfg in (candidate, incumbent):
        if cfg.get("recall10") is None or cfg.get("p95_ms") is None:
            return None
    if candidate["recall10"] < incumbent["recall10"]:
        return incumbent
    if candidate["p95_ms"] < incumbent["p95_ms"]:
        return candidate
    return incumbent


def _self_check() -> None:
    assert (
        cache_decision(
            cached_corpus="a", current_corpus="a", corpus_changed_at=0, now=10
        )
        == "serve"
    )
    assert (
        cache_decision(
            cached_corpus="a",
            current_corpus="b",
            corpus_changed_at=0,
            now=10,
            realtime=True,
        )
        == "recompute"
    )
    assert fanout_plan(2500)["waves"] == 3
    print("atlas_search_cache_policy self-check ok")


if __name__ == "__main__":
    _self_check()
