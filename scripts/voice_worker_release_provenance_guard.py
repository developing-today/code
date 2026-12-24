#!/usr/bin/env python3
"""Guard for Voice line Worker release provenance (code#28813).

Distinct from the env guard: a release must record where it came
from. Source SHA present, version monotonic, secrets named only
(never valued), and a rollback version recorded before release.
"""

from __future__ import annotations


def evaluate(release: dict) -> list[str]:
    findings: list[str] = []
    if not release.get("source_sha"):
        findings.append("release-without-source-sha")
    version = release.get("version")
    previous = release.get("previous_version")
    if version is None:
        findings.append("release-without-version")
    elif previous is not None and version <= previous:
        findings.append("release-version-not-monotonic")
    if not release.get("rollback_version"):
        findings.append("release-without-rollback-version")
    elif version is not None and release["rollback_version"] >= version:
        findings.append("rollback-version-not-older")
    for name, value in (release.get("secrets") or {}).items():
        if value not in (None, "", "named-only"):
            findings.append(f"secret-valued-not-named:{name}")
    if release.get("event") != "release" and release.get("certified"):
        findings.append("non-release-event-certified")
    return findings


def _self_check() -> None:
    ok = {
        "source_sha": "abc",
        "version": 3,
        "previous_version": 2,
        "rollback_version": 2,
        "secrets": {"TOKEN": "named-only"},
        "event": "release",
    }
    assert evaluate(ok) == []
    assert "release-without-source-sha" in evaluate({})


if __name__ == "__main__":
    _self_check()
    print("voice_worker_release_provenance_guard self-check ok")
