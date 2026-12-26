#!/usr/bin/env python3
"""Voice line Worker release environment guard (#28813).

The Voice line Worker release workflow keeps failing in
verify-environment. This guard pins the environment-check contract:
required secrets are reported by name only (never by value), a
missing name fails closed, and a non-release event must not be
certified against the release environment.
"""

import re
import sys

NAME_RE = re.compile(r"^[A-Z][A-Z0-9_]{2,63}$")
RELEASE_EVENTS = {"workflow_dispatch", "release"}


def findings(record):
    """Return contract violations for one verify-environment record."""
    out = []
    if not isinstance(record, dict):
        return ["environment record is not an object"]
    required = record.get("required")
    present = record.get("present")
    if not isinstance(required, list) or not required:
        out.append("required secret names are unset: nothing was verified")
        required = []
    if not isinstance(present, list):
        out.append("present secret names are not a list")
        present = []
    for name in required + present:
        if not isinstance(name, str) or not NAME_RE.match(name):
            out.append(f"secret name {name!r} is not a valid environment variable name")
    if len(set(required)) != len(required):
        out.append("required secret names contain duplicates")
    missing = [name for name in required if name not in present]
    for name in missing:
        out.append(
            f"required secret {name} is missing (named only, value never disclosed)"
        )
    if record.get("values_disclosed") is True:
        out.append("secret values were disclosed in the check output: names only, ever")
    event = record.get("event")
    if record.get("environment") == "release" and event not in RELEASE_EVENTS:
        out.append(
            f"event {event!r} must not be certified against the release environment"
        )
    if record.get("verified") is True and out:
        out.append("environment was marked verified despite violations")
    return out


GOOD = {
    "required": ["VOICE_WORKER_TOKEN", "VOICE_WORKER_ACCOUNT"],
    "present": ["VOICE_WORKER_TOKEN", "VOICE_WORKER_ACCOUNT"],
    "values_disclosed": False,
    "event": "workflow_dispatch",
    "environment": "release",
    "verified": True,
}


def self_check():
    assert findings(GOOD) == []
    assert findings({**GOOD, "present": ["VOICE_WORKER_TOKEN"], "verified": False})
    assert findings({**GOOD, "values_disclosed": True})
    assert findings({**GOOD, "event": "push"})
    print("voice_worker_env_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
