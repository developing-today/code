#!/usr/bin/env python3
"""Host restore-drill scheduling and adoption gate (#22236, IDEA-0168).

The missing-success alarm landed as `id host drill-status`; what
remains is the cadence and the cross-host adoption rule. This policy
core decides, per hosted world: when the next restore drill is due
(fixed cadence from the last *successful* drill, with deterministic
per-world jitter so a fleet does not drill in lockstep), when the
absence of success becomes an alarm (no success within cadence +
grace, or a failed drill not yet followed by a success), and whether
another host may adopt the world (only on a recent successful drill
whose checksum matches the world's current head, and only when the
source host is retired or unreachable past the adoption window --
never while the source is healthy, which would split-brain).
Pure policy core; host state-machine wiring remains on #22236.
"""

import hashlib
import sys

DEFAULT_CADENCE_SECONDS = 7 * 24 * 3600
DEFAULT_GRACE_SECONDS = 2 * 24 * 3600
DEFAULT_ADOPT_WINDOW_SECONDS = 24 * 3600
JITTER_FRACTION = 0.1


def _jitter(world_id, cadence):
    digest = hashlib.sha256(world_id.encode()).digest()
    span = int(cadence * JITTER_FRACTION)
    return int.from_bytes(digest[:4], "big") % (span + 1) if span else 0


class DrillPolicy:
    def __init__(
        self,
        cadence=DEFAULT_CADENCE_SECONDS,
        grace=DEFAULT_GRACE_SECONDS,
        adopt_window=DEFAULT_ADOPT_WINDOW_SECONDS,
    ):
        if min(cadence, grace, adopt_window) <= 0:
            raise ValueError("cadence, grace and adopt_window positive")
        self.cadence = cadence
        self.grace = grace
        self.adopt_window = adopt_window

    def next_due(self, world_id, last_success_at):
        """Next drill time; a world never drilled successfully is due now
        (signalled by returning None)."""
        if last_success_at is None:
            return None
        return last_success_at + self.cadence + _jitter(world_id, self.cadence)

    def status(self, world_id, last_success_at, last_attempt_at, last_attempt_ok, now):
        """One of 'ok', 'due', 'alarm' with a named reason."""
        if last_success_at is None:
            return "alarm", "no successful restore drill on record"
        if (
            last_attempt_at is not None
            and not last_attempt_ok
            and last_attempt_at > last_success_at
        ):
            if now - last_attempt_at > self.grace:
                return "alarm", "failed drill not followed by success"
            return "due", "retry after failed drill"
        due = self.next_due(world_id, last_success_at)
        if now > due + self.grace:
            return "alarm", "no successful drill within cadence + grace"
        if now >= due:
            return "due", "cadence reached"
        return "ok", "drill current"

    def may_adopt(
        self,
        world_id,
        last_success_at,
        drill_checksum,
        head_checksum,
        source_state,
        source_unreachable_since,
        now,
    ):
        """Cross-host adoption gate. Returns (bool, reason)."""
        if last_success_at is None:
            return False, "no successful drill to adopt from"
        if last_success_at > now:
            return False, "last successful drill is in the future"
        if not all(
            isinstance(checksum, str) and checksum.strip()
            for checksum in (drill_checksum, head_checksum)
        ):
            return False, "both drill and world-head checksums are required"
        if drill_checksum != head_checksum:
            return False, "drill checksum does not match world head"
        if now - last_success_at > self.cadence + self.grace:
            return False, "last successful drill too old to adopt from"
        if source_state == "healthy":
            return False, "source host healthy; adoption would split-brain"
        if source_state == "retired":
            return True, "source retired, drill current and matching"
        if source_state == "unreachable":
            if (
                source_unreachable_since is None
                or now - source_unreachable_since < self.adopt_window
            ):
                return False, "source unreachable but adoption window open"
            return True, "source unreachable past adoption window"
        return False, f"unknown source state {source_state!r}"


def _self_check():
    pol = DrillPolicy(cadence=1000, grace=200, adopt_window=100)
    assert pol.status("w1", None, None, False, now=0)[0] == "alarm"
    assert pol.status("w1", 0, 0, True, now=500)[0] == "ok"
    assert pol.status("w1", 0, 0, True, now=5000)[0] == "alarm"
    ok, _ = pol.may_adopt("w1", 4900, "abc", "abc", "retired", None, 5000)
    assert ok
    ok, _ = pol.may_adopt("w1", 4900, "abc", "abc", "healthy", None, 5000)
    assert not ok
    print("restore_drill_schedule self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
