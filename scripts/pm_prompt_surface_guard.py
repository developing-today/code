#!/usr/bin/env python3
"""PM-stack prompt & chat surface guard (#9539).

Prompt widgets are scoped (section, page, PM-stack generic,
generic agent access, specialized variants) with explicit target
and mode; async submission returns a checkable ID reusing the
fleet queue, never a second queue; decision variants allow
"not confident" answers with effort steering and default
fallbacks; chat defaults (Muse hook immediately or medium-high
queue item on auto/workhorse) stay overridable; the core slice
lands before chat surface and decision variant; the epic never
closes on subtask completion alone.
"""

SCOPES = ("section", "page", "pm-stack", "generic-agent",
          "specialized-variant")

def evaluate(snap):
    f = []
    scopes = snap.get("widget_scopes") or []
    for s in SCOPES:
        if s not in scopes:
            f.append("widget-scope-missing:" + s)
    if not snap.get("target_selector"):
        f.append("no-target-selector")
    if snap.get("async") and not snap.get("checkable_id"):
        f.append("async-without-checkable-id")
    if snap.get("second_queue_invented"):
        f.append("second-queue-invented")
    if snap.get("decision_variant") and not snap.get(
            "not_confident_allowed"):
        f.append("decision-variant-without-not-confident")
    if not snap.get("defaults_overridable"):
        f.append("chat-defaults-not-overridable")
    if snap.get("chat_or_decision_before_core"):
        f.append("chat-or-decision-before-core-slice")
    if snap.get("epic_closed_on_subtasks"):
        f.append("epic-closed-on-subtask-completion")
    return f

def _self_check():
    ok = {"widget_scopes": list(SCOPES), "target_selector": True,
          "async": True, "checkable_id": True,
          "second_queue_invented": False,
          "decision_variant": True, "not_confident_allowed": True,
          "defaults_overridable": True,
          "chat_or_decision_before_core": False,
          "epic_closed_on_subtasks": False}
    assert evaluate(ok) == []
    assert "second-queue-invented" in evaluate(
        dict(ok, second_queue_invented=True))
    print("pm_prompt_surface_guard self-check OK")

if __name__ == "__main__":
    _self_check()
