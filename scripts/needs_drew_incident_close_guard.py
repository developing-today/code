#!/usr/bin/env python3
"""Guard needs-drew alert incidents closing when the question resolves (#8605)."""


def evaluate(rec):
    f = []
    key = rec.get("key", "")
    if not key.startswith("needs-drew:"):
        f.append("incident key is not needs-drew:<ledgerId>")
    if rec.get("duplicate_open_incidents", 0) > 1:
        f.append("duplicate open incidents for one question")
    resolved = rec.get("answered") or rec.get("task_cancelled")
    if resolved and rec.get("incident_status") == "open":
        f.append("answered/cancelled question still has open incident")
    if rec.get("incident_status") == "closed" and not resolved:
        f.append("incident closed before answer or cancellation")
    if rec.get("incident_status") == "closed" and not rec.get("closed_at"):
        f.append("closed incident missing closed_at")
    if rec.get("answered") and rec.get("push_after_answer"):
        f.append("push sent after answer recorded")
    if resolved and rec.get("manual_close_only"):
        f.append("incident close required manual store write")
    return f


def self_check():
    assert (
        evaluate(
            {
                "key": "needs-drew:x",
                "answered": True,
                "incident_status": "closed",
                "closed_at": "t",
            }
        )
        == []
    )
    return True


if __name__ == "__main__":
    self_check()
    print("needs_drew_incident_close_guard self-check ok")
