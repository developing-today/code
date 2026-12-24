#!/usr/bin/env python3
"""Rust release-profile observability flags guard (#27279).

Production Rust services need frame pointers for eBPF/perf stack
walking and line-table debuginfo for symbolized backtraces, without
paying for full debuginfo in the shipped artifact:

* ``-C force-frame-pointers=yes`` -- without it, frame-pointer
  unwinding truncates stacks at the first optimized frame.
* ``-C debuginfo=line-tables-only`` (Cargo ``debug = "line-tables-only"``)
  -- ``0``/``none`` leaves backtraces unsymbolized; ``full``/``2``
  bloats the artifact and, combined with ``strip = true`` and no
  ``split-debuginfo``, throws the symbols away entirely.
* ``-C dwarf-version`` must be pinned to a value the fleet's
  profilers parse (4 or 5); an unpinned default drifts with rustc.
* The CPU/size cost of the flags must be benchmarked and recorded,
  not assumed -- an unmeasured observability tax is how the flags
  get quietly dropped again.
"""

from __future__ import annotations

import re

SUPPORTED_DWARF = (4, 5)


class ObservabilityError(ValueError):
    pass


def _flag(text, name):
    m = re.search(r"-C\s*" + re.escape(name) + r"=([^\s\"']+)", text)
    return m.group(1) if m else None


def audit_flags(text, benchmark=None):
    """Audit a RUSTFLAGS/.cargo/config string. ``benchmark`` is the
    recorded measurement dict {cpu_pct, size_pct} or None."""
    findings = []
    fp = _flag(text, "force-frame-pointers")
    if fp is None:
        findings.append("observability-frame-pointers-unset")
    elif fp.lower() not in ("yes", "true"):
        findings.append("observability-frame-pointers-disabled")
    dbg = _flag(text, "debuginfo")
    if dbg is None or dbg.lower() in ("0", "none"):
        findings.append("observability-debuginfo-missing")
    elif dbg.lower() in ("full", "2"):
        findings.append("observability-debuginfo-full-in-artifact")
    elif dbg.lower() not in ("line-tables-only", "1", "limited"):
        findings.append("observability-debuginfo-unknown-value")
    dwarf = _flag(text, "dwarf-version")
    if dwarf is None:
        findings.append("observability-dwarf-version-unpinned")
    elif not dwarf.isdigit() or int(dwarf) not in SUPPORTED_DWARF:
        findings.append("observability-dwarf-version-unsupported")
    if benchmark is None:
        findings.append("observability-cost-unbenchmarked")
    else:
        for key in ("cpu_pct", "size_pct"):
            if key not in benchmark:
                findings.append(f"observability-benchmark-missing-{key}")
    return list(dict.fromkeys(findings))


def audit_profile(profile, benchmark=None):
    """Audit a parsed Cargo [profile.release]-ish dict."""
    if not isinstance(profile, dict):
        raise ObservabilityError("profile must be a dict")
    findings = []
    debug = profile.get("debug")
    if debug is None or debug in (0, False, "none"):
        findings.append("observability-debuginfo-missing")
    elif debug in (2, True, "full"):
        findings.append("observability-debuginfo-full-in-artifact")
        if profile.get("strip") in (True, "symbols", "debuginfo") and not profile.get(
            "split-debuginfo"
        ):
            findings.append("observability-strip-discards-symbols")
    elif debug not in (1, "line-tables-only", "limited"):
        findings.append("observability-debuginfo-unknown-value")
    rustflags = " ".join(profile.get("rustflags", []))
    if "force-frame-pointers" not in rustflags:
        findings.append("observability-frame-pointers-unset")
    if "dwarf-version" not in rustflags:
        findings.append("observability-dwarf-version-unpinned")
    if benchmark is None:
        findings.append("observability-cost-unbenchmarked")
    return list(dict.fromkeys(findings))


def _self_check():
    good = (
        "-C force-frame-pointers=yes -C debuginfo=line-tables-only -C dwarf-version=5"
    )
    assert audit_flags(good, {"cpu_pct": 0.4, "size_pct": 3.1}) == []
    bad = audit_flags("-C force-frame-pointers=no -C debuginfo=0")
    assert "observability-frame-pointers-disabled" in bad
    assert "observability-debuginfo-missing" in bad
    assert "observability-dwarf-version-unpinned" in bad
    assert "observability-cost-unbenchmarked" in bad
    print("rust_observability_flags_guard self-check ok")


if __name__ == "__main__":
    _self_check()
