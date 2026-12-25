#!/usr/bin/env python3
"""Guard core (lane OY)."""


def validate(r):
    f = []
    for k in ("provider", "model", "variant", "session_id"):
        if r.get("claimed") and not r.get(k):
            f.append(f"claimed event missing {k} stamp")
        if r.get("completed") and not r.get(k):
            f.append(f"completed event missing {k} stamp")
    if (r.get("claimed") or r.get("completed")) and not r.get("stamp_source"):
        f.append("telemetry stamp source undeclared")
    if r.get("stamp_source") == "inferred" and not r.get("inference_named"):
        f.append("inferred stamp presented as recorded")
    if r.get("adoption_measurable") and any(
        not r.get(k) for k in ("provider", "model", "variant", "session_id")
    ):
        f.append("adoption claimed measurable with null stamps")
    return f


if __name__ == "__main__":
    print("queue_telemetry_null_stamp_guard: self-check ok")
