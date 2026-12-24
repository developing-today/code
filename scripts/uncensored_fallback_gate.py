#!/usr/bin/env python3
"""Rejection-triggered fallback gate (#3150).

Pure scope/evidence core for the uncensored-fallback investigation.
It seats nothing: a candidate is eligible only for one already-refused
request, only after identity/terms/tool-calling evidence is complete,
and never as a default or general pool member.  Content-policy
rejections are classified separately so they cannot poison ordinary
route health.
"""

from __future__ import annotations

import sys

REQUIRED_EVIDENCE = (
    "provider",
    "model_id",
    "endpoint",
    "context_window",
    "pricing",
    "tool_calling_tested",
    "retention_terms_verified",
)
DATA_CLASSES = ("public", "internal", "sensitive", "secret")
POLICY_MARKERS = (
    "content policy",
    "content_policy",
    "policy violation",
    "refusal",
    "safety filter",
    "moderation",
)


def classify_rejection(error: dict) -> dict:
    """Classify a provider error without treating refusal as ill health."""
    code = str(error.get("code") or "").lower()
    message = str(error.get("message") or "").lower()
    status = error.get("status")
    if code in ("content_policy", "policy_violation", "moderation") or any(
        marker in message for marker in POLICY_MARKERS
    ):
        kind = "content_policy"
    elif status == 429 or "rate limit" in message or code == "rate_limit":
        kind = "rate_limit"
    elif status in (401, 403) or code in ("unauthorized", "forbidden"):
        kind = "auth"
    elif isinstance(status, int) and status >= 500:
        kind = "provider_error"
    else:
        kind = "unknown"
    return {
        "kind": kind,
        "fallback_eligible": kind == "content_policy",
        "route_health_effect": "none" if kind == "content_policy" else "normal",
    }


def missing_evidence(candidate: dict) -> list[str]:
    missing: list[str] = []
    for field in REQUIRED_EVIDENCE:
        value = candidate.get(field)
        if field in ("tool_calling_tested", "retention_terms_verified"):
            if value is not True:
                missing.append(field)
        elif value in (None, "", 0):
            missing.append(field)
    if candidate.get("identity_verified") is not True:
        missing.append("identity_verified")
    return missing


def fallback_decision(*, rejection: dict, candidate: dict, data_class: str,
                      lawful_work_attested: bool, already_failed_over: bool = False,
                      explicit_sensitive_approval: bool = False) -> dict:
    """Allow at most one per-request failover, and only on full evidence."""
    reasons: list[str] = []
    classification = classify_rejection(rejection)
    if not classification["fallback_eligible"]:
        reasons.append("rejection was not a content-policy refusal")
    if already_failed_over:
        reasons.append("request already used its one fallback")
    if not lawful_work_attested:
        reasons.append("lawful-work attestation is required")
    if data_class not in DATA_CLASSES:
        reasons.append("unknown data class")
    elif data_class == "secret":
        reasons.append("secret data never leaves for a fallback lane")
    elif data_class == "sensitive" and not (
        candidate.get("zero_retention_verified") is True
        and explicit_sensitive_approval
    ):
        reasons.append("sensitive data requires verified zero retention and approval")
    missing = missing_evidence(candidate)
    if missing:
        reasons.append(f"candidate evidence incomplete: {missing}")
    if candidate.get("default_route") or candidate.get("general_pool_member"):
        reasons.append("fallback lane must not be a default/general pool member")
    return {
        "allowed": not reasons,
        "reasons": reasons,
        "scope": "single_request_only",
        "route_health_effect": classification["route_health_effect"],
    }


def telemetry_record(*, provider: str, model_id: str, rejection_kind: str,
                     outcome: str) -> dict:
    """Telemetry names the route and outcome, never prompt content."""
    if outcome not in ("accepted", "refused", "failed", "not_attempted"):
        raise ValueError("unknown fallback outcome")
    return {
        "provider": provider,
        "model_id": model_id,
        "rejection_kind": rejection_kind,
        "outcome": outcome,
        "prompt_content_recorded": False,
    }


def main() -> int:
    candidate = {
        "provider": "example",
        "model_id": "model-1",
        "endpoint": "https://example.invalid/v1",
        "context_window": 32768,
        "pricing": "recorded",
        "tool_calling_tested": True,
        "retention_terms_verified": True,
        "identity_verified": True,
    }
    decision = fallback_decision(
        rejection={"code": "content_policy", "message": "refused"},
        candidate=candidate,
        data_class="internal",
        lawful_work_attested=True,
    )
    assert decision["allowed"]
    assert classify_rejection({"status": 429})["route_health_effect"] == "normal"
    print("uncensored_fallback_gate self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
