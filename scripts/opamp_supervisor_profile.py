#!/usr/bin/env python3
"""OpAMP supervisor rollback + OTLP self-telemetry profile (#25093).

Reference-profile validation for an OpAMP supervisor (the component
that applies remote config / package updates to a collector):

Rollback safety:
- the previous known-good config/package is retained until the new one
  passes a health window;
- failed health triggers automatic rollback, with bounded attempts so
  a bad config cannot flap forever;
- config application is atomic (no half-applied config on crash).

Self-telemetry:
- the supervisor exports its own OTLP metrics/logs (not only the
  managed collector's), with service.name / service.instance.id
  resource identity;
- reporting interval is bounded (neither silent nor flooding);
- self-telemetry must not route solely through the managed collector,
  or a bad collector config blinds the supervisor too.
"""

from __future__ import annotations

import json
import sys

MIN_HEALTH_WINDOW_S = 30
MAX_REPORT_INTERVAL_S = 300
MIN_REPORT_INTERVAL_S = 5


def validate(profile: dict) -> list[dict]:
    findings: list[dict] = []

    def add(sev, code, msg):
        findings.append({"severity": sev, "code": code, "message": msg})

    rb = profile.get("rollback") or {}
    if not rb.get("retain_previous"):
        add(
            "error",
            "rollback-not-retained",
            "previous known-good config/package is not retained; "
            "rollback is impossible",
        )
    if not rb.get("auto_rollback_on_unhealthy"):
        add(
            "error",
            "rollback-not-automatic",
            "unhealthy new config does not trigger automatic rollback",
        )
    window = rb.get("health_window_seconds")
    if not isinstance(window, (int, float)) or window < MIN_HEALTH_WINDOW_S:
        add(
            "error",
            "health-window-too-short",
            f"health window {window!r} below {MIN_HEALTH_WINDOW_S}s; "
            "slow-starting collectors would roll back spuriously",
        )
    attempts = rb.get("max_attempts")
    if not isinstance(attempts, int) or not (1 <= attempts <= 5):
        add(
            "error",
            "rollback-attempts-unbounded",
            f"max_attempts {attempts!r} must be within 1..5 to prevent config flapping",
        )
    if not profile.get("atomic_config_apply"):
        add(
            "error",
            "config-apply-not-atomic",
            "config application is not atomic; a crash mid-apply can "
            "leave a half-written config",
        )

    tel = profile.get("self_telemetry") or {}
    if not tel.get("otlp_endpoint"):
        add(
            "error",
            "self-telemetry-no-endpoint",
            "supervisor has no OTLP self-telemetry endpoint",
        )
    for signal in ("metrics", "logs"):
        if not tel.get(signal):
            add(
                "warning",
                f"self-telemetry-no-{signal}",
                f"supervisor self-telemetry {signal} disabled",
            )
    attrs = tel.get("resource_attributes") or {}
    for required in ("service.name", "service.instance.id"):
        if not attrs.get(required):
            add(
                "error",
                "self-telemetry-identity",
                f"self-telemetry resource attributes missing {required}",
            )
    interval = tel.get("report_interval_seconds")
    if not isinstance(interval, (int, float)) or not (
        MIN_REPORT_INTERVAL_S <= interval <= MAX_REPORT_INTERVAL_S
    ):
        add(
            "error",
            "report-interval-out-of-bounds",
            f"report interval {interval!r} outside "
            f"{MIN_REPORT_INTERVAL_S}..{MAX_REPORT_INTERVAL_S}s",
        )
    if tel.get("via_managed_collector_only"):
        add(
            "error",
            "self-telemetry-blinded-by-collector",
            "self-telemetry routes only through the managed collector; "
            "a bad collector config would blind the supervisor",
        )
    return findings


GOOD = {
    "rollback": {
        "retain_previous": True,
        "auto_rollback_on_unhealthy": True,
        "health_window_seconds": 120,
        "max_attempts": 3,
    },
    "atomic_config_apply": True,
    "self_telemetry": {
        "otlp_endpoint": "https://otel.example.net:4317",
        "metrics": True,
        "logs": True,
        "resource_attributes": {
            "service.name": "opamp-supervisor",
            "service.instance.id": "host-1",
        },
        "report_interval_seconds": 60,
        "via_managed_collector_only": False,
    },
}


def main(argv: list[str]) -> int:
    profile = json.loads(argv[1]) if len(argv) > 1 else GOOD
    findings = validate(profile)
    for f in findings:
        print(f"{f['severity']}: {f['code']}: {f['message']}")
    if not findings:
        print("ok: profile conforms")
    return 1 if any(f["severity"] == "error" for f in findings) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
