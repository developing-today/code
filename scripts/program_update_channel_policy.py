#!/usr/bin/env python3
"""Program update-channel policy core (developing-today/code#8546).

Bounded slice: the channel/envelope decision logic behind the install
record's policy field. Host wiring (registry/pkarr/file discovery,
the v1 import pipeline, state migration) stays with the umbrella;
this module decides, given verified facts, whether a candidate is an
update at all, whether it may apply under a tracking policy, and
what must be shown to the world owner when it may not.

Rules carried from the issue:
- A channel is one author's version line for one program name: the
  (author_key, name) pair. A fork is a different line, never tracked.
- ``pinned`` (the default) never changes without a fresh install
  decision; discovery reports availability only.
- Discovery is pull-based at world-owner action; no background
  auto-fetch for any policy.
- The candidate runs import verification first (hash, signature,
  ABI fit, provenance). Then the D4 envelope decides: same ABI
  descriptor, no widened required capabilities, state migration
  succeeds, quotas re-checked at apply time. Outside the envelope,
  explicit owner approval is required and the refusal names the
  envelope term breached.
- A failed or refused update leaves the prior install untouched;
  rollback restores the previous identity.
- Path independence: the same update via local file or registry
  produces identical outcomes; ``source`` is recorded, never decided on.
"""

from __future__ import annotations

from dataclasses import dataclass, replace

PINNED = "pinned"
TRACKING = "tracking"
POLICIES = (PINNED, TRACKING)

NO_CHANGELOG = "no changelog provided"


@dataclass(frozen=True)
class InstallRecord:
    author_key: str
    name: str
    identity: str
    policy: str = PINNED
    abi: str = ""
    capabilities: frozenset = frozenset()
    quota_used: int = 0
    quota_limit: int = 0

    @property
    def line(self) -> tuple:
        return (self.author_key, self.name)


@dataclass(frozen=True)
class Candidate:
    author_key: str
    name: str
    identity: str
    source: str = "file"
    hash_ok: bool = True
    signature_ok: bool = True
    abi_fit: bool = True
    provenance_ok: bool = True
    abi: str = ""
    capabilities: frozenset = frozenset()
    migration_ok: bool = True
    quota_cost: int = 0
    changelog: str = ""

    @property
    def line(self) -> tuple:
        return (self.author_key, self.name)

    @property
    def changelog_display(self) -> str:
        # Signed manifest data; absence is shown, never filled in.
        return self.changelog if self.changelog else NO_CHANGELOG


@dataclass(frozen=True)
class Decision:
    status: str  # apply | report_only | approval_required | refuse | not_update
    reasons: tuple = ()
    from_identity: str = ""
    to_identity: str = ""
    changelog: str = NO_CHANGELOG
    capability_delta: tuple = ()
    abi_changed: bool = False
    migration_ok: bool = True


def discover(install: InstallRecord, candidate: Candidate,
             owner_action: bool = True) -> Decision:
    """Discovery verdict before any application decision."""
    base = dict(from_identity=install.identity,
                to_identity=candidate.identity,
                changelog=candidate.changelog_display)
    if install.policy not in POLICIES:
        return Decision("refuse", (f"unknown_policy:{install.policy}",), **base)
    if not owner_action:
        # Pull-based only: no background auto-fetch for any policy.
        return Decision("refuse", ("background_fetch_refused",), **base)
    if candidate.line != install.line:
        # A different (author, name) is a new install, not an update.
        return Decision("not_update", ("different_line",), **base)
    if candidate.identity == install.identity:
        return Decision("report_only", ("already_current",), **base)
    if install.policy == PINNED:
        return Decision("report_only", ("pinned_availability_only",), **base)
    return Decision("candidate", (), **base)


def evaluate_update(install: InstallRecord, candidate: Candidate,
                    owner_approval: bool = False) -> Decision:
    """Full envelope decision for applying ``candidate`` to ``install``."""
    found = discover(install, candidate, owner_action=True)
    if found.status != "candidate":
        return found

    widened = tuple(sorted(candidate.capabilities - install.capabilities))
    abi_changed = candidate.abi != install.abi
    base = dict(from_identity=install.identity,
                to_identity=candidate.identity,
                changelog=candidate.changelog_display,
                capability_delta=widened,
                abi_changed=abi_changed,
                migration_ok=candidate.migration_ok)

    verification = tuple(
        name for name, ok in (
            ("hash", candidate.hash_ok),
            ("signature", candidate.signature_ok),
            ("abi_fit", candidate.abi_fit),
            ("provenance", candidate.provenance_ok),
        ) if not ok
    )
    if verification:
        # Import verification failure is never approval-overridable.
        return Decision("refuse",
                        tuple(f"verification_failed:{v}" for v in verification),
                        **base)

    envelope = []
    if abi_changed:
        envelope.append("abi_descriptor_changed")
    if widened:
        envelope.append("capabilities_widened")
    if not candidate.migration_ok:
        envelope.append("migration_failed")
    if install.quota_limit and \
            install.quota_used + candidate.quota_cost > install.quota_limit:
        envelope.append("quota_exceeded")

    if envelope and not owner_approval:
        return Decision("approval_required", tuple(envelope), **base)
    return Decision("apply", tuple(envelope), **base)


def apply_update(install: InstallRecord, candidate: Candidate,
                 owner_approval: bool = False):
    """Return (record, decision). Refusal leaves the install untouched."""
    decision = evaluate_update(install, candidate, owner_approval)
    if decision.status != "apply":
        return install, decision
    updated = replace(
        install,
        identity=candidate.identity,
        abi=candidate.abi,
        capabilities=frozenset(candidate.capabilities),
        quota_used=install.quota_used + candidate.quota_cost,
        # Policy is preserved across the act.
        policy=install.policy,
    )
    return updated, decision


def rollback(current: InstallRecord, previous: InstallRecord) -> InstallRecord:
    """Restore the previous install byte-identically (same line only)."""
    if current.line != previous.line:
        raise ValueError("rollback across lines is a new install, not rollback")
    return previous


def _self_check() -> None:
    install = InstallRecord("alice", "notes", "v1", TRACKING, "abi1",
                            frozenset({"storage"}), 10, 100)
    cand = Candidate("alice", "notes", "v2", "registry", abi="abi1",
                     capabilities=frozenset({"storage"}), quota_cost=5)
    updated, decision = apply_update(install, cand)
    assert decision.status == "apply" and updated.identity == "v2"
    assert updated.policy == TRACKING
    print("program_update_channel_policy self-check ok")


if __name__ == "__main__":
    _self_check()
