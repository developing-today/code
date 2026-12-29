#!/usr/bin/env python3
"""TUF-style rollback as a new channel decision core (#22396).

A deliberate rollback is a newly authorized channel decision naming the
older verified digest and a compatible checkpoint. An old signed
announcement alone can never supersede newer accepted metadata:
versions only move forward, and moving the target digest backward
requires a fresh decision whose version exceeds the accepted one.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class Announcement:
    version: int
    digest: str
    checkpoint: str
    signed_by: tuple  # role names that signed
    rollback_of: int = 0  # accepted version this decision supersedes, 0 = none


@dataclass
class Channel:
    accepted_version: int = 0
    accepted_digest: str = ""
    accepted_checkpoint: str = ""
    required_roles: tuple = ("targets",)
    threshold: int = 1
    known_digests: frozenset = frozenset()  # previously verified digests
    previously_accepted: frozenset = (
        frozenset()
    )  # digests once accepted (rollback targets)
    compatible_checkpoints: frozenset = frozenset()

    def evaluate(self, ann):
        """Return (accepted: bool, reason: str). Never mutates on refusal."""
        if ann.version <= self.accepted_version:
            return (
                False,
                "stale-version: old announcement cannot supersede newer metadata",
            )
        signers = [r for r in ann.signed_by if r in self.required_roles]
        if len(set(signers)) < self.threshold:
            return False, "insufficient-signatures"
        is_rollback = (
            bool(self.accepted_digest)
            and ann.digest != self.accepted_digest
            and ann.digest in self.previously_accepted
        )
        if is_rollback:
            if ann.rollback_of != self.accepted_version:
                return False, "rollback must name the accepted version it supersedes"
            if ann.checkpoint not in self.compatible_checkpoints:
                return False, "rollback checkpoint not compatible"
        elif ann.digest not in self.known_digests and self.known_digests:
            return False, "digest not previously verified"
        self.accepted_version = ann.version
        self.accepted_digest = ann.digest
        self.accepted_checkpoint = ann.checkpoint
        return True, "rollback-decision" if is_rollback else "forward"


def _self_check():
    ch = Channel(
        accepted_version=5,
        accepted_digest="new",
        accepted_checkpoint="cp5",
        known_digests=frozenset({"new", "old"}),
        previously_accepted=frozenset({"new", "old"}),
        compatible_checkpoints=frozenset({"cp4"}),
    )
    ok, _ = ch.evaluate(Announcement(4, "old", "cp4", ("targets",)))
    assert not ok and ch.accepted_version == 5
    ok, why = ch.evaluate(Announcement(6, "old", "cp4", ("targets",), rollback_of=5))
    assert ok and why == "rollback-decision" and ch.accepted_digest == "old"
    print("channel_rollback_decision self-check ok")


if __name__ == "__main__":
    _self_check()
