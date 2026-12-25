#!/usr/bin/env python3
"""Platform conformance shortfall policy (developing-today/code#21467).

Bounded slice: the verdict logic for the 6-suite id-platform-
conformance kit and the cross-platform app capability-shortfall
matrix. Witness execution and CLI wiring stay with the umbrella;
this module decides what counts as conformance:

- All six suites must pass *with evidence*; a missing suite or a
  pass without evidence is a shortfall, never a pass.
- Capability honesty: an app/platform pair short of a required
  capability is a named shortfall row, not a silent degradation.
- Negative probes (CWE-22 path traversal, SSRF) conform only when
  the probe is refused; an allowed probe is a failure.
- Pre-flight diffs are dry-run: computing a diff never mutates its
  inputs, and removing a capability requires a change notice.
"""

from __future__ import annotations

import copy

SUITES = (
    "capability_honesty",  # incl. CWE-22 / SSRF negative probes
    "aria_degradation_parity",  # 51-component ARIA/degradation parity
    "specialization_disclosure",
    "preflight_change_notice",
    "three_clock_replay",
    "dry_run_diff",
)

NEGATIVE_PROBES = ("cwe22_path_traversal", "ssrf")


def suite_findings(results: dict) -> tuple:
    """Findings for one conformance run: {suite: {status, evidence}}."""
    findings = []
    for suite in SUITES:
        entry = results.get(suite)
        if entry is None:
            findings.append(f"suite_missing:{suite}")
            continue
        status = entry.get("status")
        if status != "pass":
            findings.append(f"suite_not_passing:{suite}:{status}")
        elif not str(entry.get("evidence", "")).strip():
            findings.append(f"suite_pass_without_evidence:{suite}")
    for suite in sorted(set(results) - set(SUITES)):
        findings.append(f"suite_unknown:{suite}")
    return tuple(findings)


def conforms(results: dict) -> bool:
    return suite_findings(results) == ()


def probe_findings(probes: dict) -> tuple:
    """Negative probes conform only when refused."""
    findings = []
    for probe in NEGATIVE_PROBES:
        outcome = probes.get(probe)
        if outcome is None:
            findings.append(f"probe_missing:{probe}")
        elif outcome != "refused":
            findings.append(f"probe_not_refused:{probe}:{outcome}")
    return tuple(findings)


def shortfall_rows(apps) -> tuple:
    """Capability-shortfall matrix rows, deterministically ordered.

    Each app: {name, platform, required: [...], available: [...],
    suites: {suite: {status, evidence}}}.
    """
    rows = []
    for app in apps:
        required = set(app.get("required", ()))
        available = set(app.get("available", ()))
        missing = tuple(sorted(required - available))
        findings = suite_findings(app.get("suites", {}))
        rows.append(
            {
                "app": app.get("name", ""),
                "platform": app.get("platform", ""),
                "missing_capabilities": missing,
                "suite_findings": findings,
                "conforms": not missing and not findings,
            }
        )
    rows.sort(key=lambda r: (r["app"], r["platform"]))
    return tuple(rows)


def diff_platforms(before: dict, after: dict) -> dict:
    """Dry-run pre-flight diff; inputs are never mutated."""
    before_copy = copy.deepcopy(before)
    after_copy = copy.deepcopy(after)
    caps_before = set(before_copy.get("capabilities", ()))
    caps_after = set(after_copy.get("capabilities", ()))
    removed = tuple(sorted(caps_before - caps_after))
    added = tuple(sorted(caps_after - caps_before))
    return {
        "added_capabilities": added,
        "removed_capabilities": removed,
        # Removing a capability is a breaking change: notice required.
        "change_notice_required": bool(removed),
        "dry_run": True,
    }


def change_notice_findings(diff: dict, notice: str = "") -> tuple:
    if diff.get("change_notice_required") and not notice.strip():
        return ("capability_removed_without_change_notice",)
    return ()


def _self_check() -> None:
    full = {suite: {"status": "pass", "evidence": "run-1"} for suite in SUITES}
    assert conforms(full)
    assert not conforms({})
    assert probe_findings({p: "refused" for p in NEGATIVE_PROBES}) == ()
    print("platform_conformance_shortfall self-check ok")


if __name__ == "__main__":
    _self_check()
