#!/usr/bin/env python3
"""Automatic context propagation guard (#10357).

Origin context captured once at the outermost point and
inherited downstream with zero per-call model effort; chained
calls extend the record, never restart it; acting user-context
distinguished on shared hosts; no secret values in context.
"""


def evaluate(s):
    f = []
    if not s.get("captured_once_at_outermost"):
        f.append("context-not-captured-once")
    if not s.get("inherited_downstream"):
        f.append("context-not-inherited")
    if s.get("model_must_remember_per_call"):
        f.append("model-must-remember-per-call")
    if not s.get("chain_extended_not_restarted"):
        f.append("chain-restarted-not-extended")
    if not s.get("acting_user_context_distinguished"):
        f.append("acting-context-indistinguishable")
    if not s.get("systemd_origins_distinguished"):
        f.append("systemd-origins-indistinguishable")
    if s.get("secret_values_in_context"):
        f.append("secret-values-in-context")
    if not s.get("absence_explicit_where_unexposed"):
        f.append("absence-not-explicit")
    return f


OK = {
    "captured_once_at_outermost": True,
    "inherited_downstream": True,
    "model_must_remember_per_call": False,
    "chain_extended_not_restarted": True,
    "acting_user_context_distinguished": True,
    "systemd_origins_distinguished": True,
    "secret_values_in_context": False,
    "absence_explicit_where_unexposed": True,
}


def _self_check():
    assert evaluate(OK) == []
    assert "context-not-captured-once" in evaluate(
        dict(OK, captured_once_at_outermost=False)
    )
    print("context_propagation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
