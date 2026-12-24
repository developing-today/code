#!/usr/bin/env python3
"""Guard against credit refusals masquerading as model output (code#16913).

An upstream door can refuse generation for a low AI-credits balance
and deliver that refusal as the assistant reply, with the run outcome
recorded as succeeded and zero tokens/cost. Treating that as model
output poisons downstream evidence. This pure core classifies a
reply: credits refusals and auth refusals are distinct named classes
(both need an owner action, neither is a model answer), and a refusal
recorded as success is a false success.
"""

CREDITS_PHRASES = (
    "credits balance is too low",
    "insufficient credits",
    "credit balance is too low",
    "out of credits",
)
AUTH_PHRASES = (
    "unauthorized",
    "invalid api key",
    "invalid_api_key",
    "authentication failed",
    "please sign in",
    "not signed in",
)


def classify(reply_text, tokens, outcome):
    """Return finding codes for one generation result."""
    findings = []
    text = (reply_text or "").strip().lower()
    if any(p in text for p in CREDITS_PHRASES):
        findings.append("credits-refusal")
    elif any(p in text for p in AUTH_PHRASES):
        findings.append("auth-refusal")
    if findings and outcome == "succeeded":
        findings.append("false-success")
    if not text and not tokens:
        findings.append("empty-generation")
    if text and not tokens and not findings:
        # Prose with zero recorded tokens is unmetered output: the
        # accounting, not the model, is what cannot be trusted.
        findings.append("unmetered-output")
    return findings


def owner_action_required(findings):
    return any(f in ("credits-refusal", "auth-refusal") for f in findings)


def _self_check():
    assert classify("⚠ Your AI credits balance is too low to continue.",
                    0, "succeeded") == ["credits-refusal", "false-success"]
    assert classify("A real answer.", 42, "succeeded") == []
    print("credits_refusal_guard self-check ok")


if __name__ == "__main__":
    _self_check()
