#!/usr/bin/env python3
"""RFC 9520 resolution-failure cache audit for recursive resolvers (#27082).

RFC 9520 (Resolution Failure Caching) bounds how long a recursive
resolver may cache a resolution failure: the failure-cache TTL must
stay within [1s, 300s] so a transient SERVFAIL/DNSSEC failure neither
hammers the authoritative servers nor poisons clients for long.
Persistent failures additionally need backoff (exponential or linear)
rather than a fixed retry cadence, and the failure cache needs its
own memory cap, isolated from the main cache, so a failure flood
cannot evict positive answers.

This module is the executable form of that audit: feed it one
``ResolverFailureCache`` per resolver deployment (transcribed from
its config) and it returns findings; ``audit`` records the per-
resolver values alongside the findings so the audit output itself
is the record the issue asks for. It reads no live resolver and
makes no network calls.
"""

from dataclasses import dataclass, field

TTL_MIN_SECONDS = 1
TTL_MAX_SECONDS = 300
BACKOFF_KINDS = ("exponential", "linear")


@dataclass(frozen=True)
class Finding:
    code: str
    message: str


@dataclass(frozen=True)
class ResolverFailureCache:
    """One resolver's failure-cache configuration, as configured."""

    name: str
    failure_ttl_seconds: float
    backoff_kind: str
    backoff_initial_seconds: float
    backoff_max_seconds: float
    failure_cache_bytes: int
    main_cache_bytes: int
    failure_cache_isolated: bool


@dataclass
class AuditRecord:
    name: str
    failure_ttl_seconds: float
    backoff_kind: str
    backoff_initial_seconds: float
    backoff_max_seconds: float
    failure_cache_bytes: int
    main_cache_bytes: int
    failure_cache_isolated: bool
    findings: list = field(default_factory=list)

    @property
    def ok(self):
        return not self.findings


def validate(config):
    """Return the RFC 9520 findings for one resolver config."""
    findings = []
    if not TTL_MIN_SECONDS <= config.failure_ttl_seconds <= TTL_MAX_SECONDS:
        findings.append(
            Finding(
                "failure-ttl-out-of-bounds",
                f"{config.name}: failure-cache TTL "
                f"{config.failure_ttl_seconds}s outside "
                f"[{TTL_MIN_SECONDS}s, {TTL_MAX_SECONDS}s] (RFC 9520)",
            )
        )
    if config.backoff_kind not in BACKOFF_KINDS:
        findings.append(
            Finding(
                "backoff-kind",
                f"{config.name}: backoff {config.backoff_kind!r} is not "
                f"one of {BACKOFF_KINDS}; persistent SERVFAIL/DNSSEC "
                "failures need exponential or linear backoff",
            )
        )
    if config.backoff_initial_seconds < TTL_MIN_SECONDS:
        findings.append(
            Finding(
                "backoff-initial-too-small",
                f"{config.name}: backoff starts at "
                f"{config.backoff_initial_seconds}s, below the "
                f"{TTL_MIN_SECONDS}s floor",
            )
        )
    if config.backoff_max_seconds < config.backoff_initial_seconds:
        findings.append(
            Finding(
                "backoff-max-below-initial",
                f"{config.name}: backoff max {config.backoff_max_seconds}s "
                f"is below its initial {config.backoff_initial_seconds}s",
            )
        )
    if config.backoff_max_seconds > TTL_MAX_SECONDS:
        findings.append(
            Finding(
                "backoff-max-too-large",
                f"{config.name}: backoff max {config.backoff_max_seconds}s "
                f"exceeds the {TTL_MAX_SECONDS}s failure-cache bound",
            )
        )
    if config.failure_cache_bytes <= 0:
        findings.append(
            Finding(
                "failure-cache-uncapped",
                f"{config.name}: failure cache has no positive memory cap",
            )
        )
    if not config.failure_cache_isolated:
        findings.append(
            Finding(
                "failure-cache-not-isolated",
                f"{config.name}: failure cache shares the main cache "
                "budget; a failure flood can evict positive answers",
            )
        )
    elif (
        config.main_cache_bytes > 0
        and config.failure_cache_bytes >= config.main_cache_bytes
    ):
        findings.append(
            Finding(
                "failure-cache-cap-not-smaller",
                f"{config.name}: isolated failure-cache cap "
                f"{config.failure_cache_bytes} is not smaller than the "
                f"main cache {config.main_cache_bytes}",
            )
        )
    return findings


def audit(configs):
    """Audit every resolver, recording values and findings per resolver."""
    return [
        AuditRecord(
            name=config.name,
            failure_ttl_seconds=config.failure_ttl_seconds,
            backoff_kind=config.backoff_kind,
            backoff_initial_seconds=config.backoff_initial_seconds,
            backoff_max_seconds=config.backoff_max_seconds,
            failure_cache_bytes=config.failure_cache_bytes,
            main_cache_bytes=config.main_cache_bytes,
            failure_cache_isolated=config.failure_cache_isolated,
            findings=validate(config),
        )
        for config in configs
    ]


def errors(findings):
    return list(findings)
