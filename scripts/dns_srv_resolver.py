#!/usr/bin/env python3
"""DNS SRV resolver compliance, RFC 2782 (#27407).

A service-discovery SRV client must:
- Try lower Priority values first (ascending); never fall through to
  a higher Priority tier while a lower one still has candidates.
- Within one Priority tier, choose by weighted random selection
  proportional to Weight (RFC 2782's running-sum algorithm), so
  weight-0 records are picked only when every weight is 0 or the
  random draw lands on the boundary.
- Reject targets that are CNAMEs: the Target of an SRV record must
  not be an alias (RFC 2782, "Target" field).
- Abort immediately when a single SRV record has Target "." — the
  service is decidedly not available at this domain.

Records are dicts: {priority, weight, port, target} plus optional
target_is_cname=True when the caller's resolver knows the target is
an alias.
"""

from __future__ import annotations


class SrvError(ValueError):
    """Malformed or non-compliant SRV record set."""


class SrvUnavailable(SrvError):
    """Target '.' — service decidedly not available (RFC 2782)."""


def _validate_record(record):
    for field in ("priority", "weight", "port"):
        value = record.get(field)
        if not isinstance(value, int) or isinstance(value, bool):
            raise SrvError("SRV {} must be an integer".format(field))
        if not 0 <= value <= 65535:
            raise SrvError(
                "SRV {} {} out of range 0..65535".format(field, value)
            )
    target = record.get("target")
    if not isinstance(target, str) or not target:
        raise SrvError("SRV target must be a non-empty string")
    if record.get("target_is_cname"):
        raise SrvError(
            "SRV target {!r} is a CNAME; RFC 2782 forbids alias "
            "targets".format(target)
        )


def _weighted_pick(tier, randbelow):
    """Pick one record from a same-priority tier, RFC 2782 style."""
    total = sum(record["weight"] for record in tier)
    if total == 0:
        return tier[randbelow(len(tier))]
    draw = randbelow(total + 1)
    running = 0
    for record in tier:
        running += record["weight"]
        if running >= draw:
            return record
    return tier[-1]  # unreachable: running ends at total >= draw


def order_targets(records, randbelow):
    """Return records in connection-attempt order.

    `randbelow(n)` must return an int in [0, n). Raises
    SrvUnavailable for the single Target "." record and SrvError
    for malformed records or CNAME targets.
    """
    records = list(records)
    for record in records:
        _validate_record(record)
    if len(records) == 1 and records[0]["target"] == ".":
        raise SrvUnavailable(
            "SRV Target '.' : service decidedly not available"
        )
    if any(record["target"] == "." for record in records):
        raise SrvError(
            "SRV Target '.' is only meaningful as the sole record"
        )
    ordered = []
    remaining = list(records)
    while remaining:
        lowest = min(record["priority"] for record in remaining)
        tier = [r for r in remaining if r["priority"] == lowest]
        pick = _weighted_pick(tier, randbelow)
        ordered.append(pick)
        remaining.remove(pick)
    return ordered
