#!/usr/bin/env python3
"""Guard slice for #16088 (lane PS)."""

GOOD = {
    "route": "deployed-binary",
    "version_skew_named": True,
    "fallback_declared": True,
    "silent_python_fallback": False,
    "health_probed": True,
    "timeout_seconds": 10,
    "error_kind": "none",
    "retries": 1,
}


def validate(r):
    e = []
    if not (lambda v: v == "deployed-binary")(r.get("route")):
        e.append("binary_route_preferred")
    if not (lambda v: v is True)(r.get("version_skew_named")):
        e.append("skew_named")
    if not (lambda v: v is True)(r.get("fallback_declared")):
        e.append("fallback_declared")
    if not (lambda v: v is False)(r.get("silent_python_fallback")):
        e.append("no_silent_python")
    if not (lambda v: v is True)(r.get("health_probed")):
        e.append("health_probed")
    if not (lambda v: isinstance(v, (int, float)) and 0 < v <= 30)(
        r.get("timeout_seconds")
    ):
        e.append("timeout_bounded")
    if not (lambda v: v in ("none", "unreachable", "skew", "timeout"))(
        r.get("error_kind")
    ):
        e.append("error_named")
    if not (lambda v: isinstance(v, int) and 0 <= v <= 2)(r.get("retries")):
        e.append("retry_bounded")
    return e


def main():
    assert validate(GOOD) == [], validate(GOOD)
    print("OK")


if __name__ == "__main__":
    main()
