#!/usr/bin/env python3
"""Guard queue telemetry attribution consistency (code#16904).

Stamps existing is not enough: the completion event must attribute the
same provider/model/variant/session as the claim, or burn accounting
credits the wrong pool. A variant dropped between claim and complete,
a whitespace-only stamp, and completion with no claim stamps are named
findings.
"""

FIELDS = ("provider", "model", "variant", "session")


def _present(value):
    return isinstance(value, str) and value.strip() != ""


def evaluate(state):
    """Keys: claim_<field> and complete_<field> for provider, model,
    variant, session."""
    findings = []
    claim_present = {f: _present(state.get(f"claim_{f}")) for f in FIELDS}
    if not any(claim_present.values()):
        findings.append("complete-without-claim-stamps")
    for field in FIELDS:
        claim = state.get(f"claim_{field}")
        complete = state.get(f"complete_{field}")
        if isinstance(complete, str) and complete != "" and not _present(complete):
            findings.append(f"whitespace-only-{field}-stamp")
        elif claim_present[field] and not _present(complete):
            findings.append(f"{field}-dropped-on-complete")
        elif claim_present[field] and claim.strip() != complete.strip():
            findings.append(f"{field}-attribution-mismatch")
    return findings


def _self_check():
    base = {f"{p}_{f}": f"{f}-x" for p in ("claim", "complete")
            for f in FIELDS}
    assert evaluate(base) == []
    assert "provider-attribution-mismatch" in evaluate(
        {**base, "complete_provider": "other"})
    print("queue_telemetry_attribution_guard self-check ok")


if __name__ == "__main__":
    _self_check()
