#!/usr/bin/env python3
"""Standing approvals for an action class in owner review core (#22393).

Owner review approves a refused action exactly once by default. A
standing approval covers an action *class* only within explicit bounds:
named class, scope prefix, expiry, and a use cap; every use is audited,
revocation is immediate, and anything outside the bounds falls back to
one-time owner review (never silent approval).
"""
from dataclasses import dataclass, field


@dataclass
class StandingApproval:
    action_class: str
    scope_prefix: str
    expires_at: int
    max_uses: int
    granted_by: str
    uses: int = 0
    revoked: bool = False
    audit: list = field(default_factory=list)

    def covers(self, action_class, scope, now):
        if self.revoked:
            return False, "revoked"
        if now >= self.expires_at:
            return False, "expired"
        if action_class != self.action_class:
            return False, "class-mismatch"
        if not scope.startswith(self.scope_prefix):
            return False, "scope-outside"
        if self.uses >= self.max_uses:
            return False, "use-cap-reached"
        return True, "covered"

    def use(self, action_class, scope, now):
        ok, why = self.covers(action_class, scope, now)
        self.audit.append((now, action_class, scope, why))
        if ok:
            self.uses += 1
        return ok, why

    def revoke(self, now):
        self.revoked = True
        self.audit.append((now, "revoke", self.action_class, "revoked"))


def decide(approvals, action_class, scope, now):
    """'standing' if a live approval covers it, else 'owner-review-once'."""
    for ap in approvals:
        ok, _ = ap.covers(action_class, scope, now)
        if ok:
            ap.use(action_class, scope, now)
            return "standing"
    return "owner-review-once"


def _self_check():
    ap = StandingApproval("merge-ready-pr", "repo:code/", expires_at=100,
                          max_uses=2, granted_by="owner")
    assert decide([ap], "merge-ready-pr", "repo:code/pr/1", 10) == "standing"
    assert decide([ap], "delete-repo", "repo:code/", 10) == "owner-review-once"
    assert decide([ap], "merge-ready-pr", "repo:other/pr/2", 10) == "owner-review-once"
    print("standing_approval_policy self-check ok")


if __name__ == "__main__":
    _self_check()
