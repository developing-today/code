#!/usr/bin/env python3
"""Freshness guard for the Roc package conformance record (#26124).

Lane GA landed the generated record (package, surface modules, purity
claim, witness or explicit GAP). A generated record is only "living" if
staleness is detectable: this core compares a recorded snapshot against
the current inventory and names every drift. Witness regressions
(witnessed -> GAP) and gap-count growth are findings, never silently
absorbed; a gap may only grow under an unexpired waiver naming the
package. Pure stdlib; the caller supplies both snapshots.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Row:
    package: str
    modules: tuple[str, ...]
    purity: str
    witnessed: bool


def _index(rows, label):
    out = {}
    for row in rows:
        if not row.package or row.package in out:
            raise ValueError(f"{label}: duplicate or empty package {row.package!r}")
        out[row.package] = row
    return out


def check_freshness(recorded, current, *, waivers=(), today=""):
    """Return sorted findings; empty means the record is fresh.

    waivers: iterable of (package, expires_iso_date). A waiver covers a
    witness regression / new gap only while today <= expires.
    """
    rec = _index(recorded, "recorded")
    cur = _index(current, "current")
    waiver = {}
    for package, expires in waivers:
        if package in waiver:
            raise ValueError(f"duplicate waiver for {package!r}")
        waiver[package] = expires

    def waived(package):
        return package in waiver and today and today <= waiver[package]

    findings = []
    for package in sorted(cur.keys() - rec.keys()):
        findings.append(f"unrecorded-package:{package}")
    for package in sorted(rec.keys() - cur.keys()):
        findings.append(f"vanished-package:{package}")
    for package in sorted(rec.keys() & cur.keys()):
        old, new = rec[package], cur[package]
        if old.modules != new.modules:
            findings.append(f"surface-changed:{package}")
        if old.purity != new.purity:
            findings.append(f"purity-changed:{package}:{old.purity}->{new.purity}")
        if old.witnessed and not new.witnessed and not waived(package):
            findings.append(f"witness-regressed:{package}")
    rec_gaps = sum(1 for r in rec.values() if not r.witnessed)
    cur_gaps = sum(1 for r in cur.values() if not r.witnessed)
    unwaived_new_gaps = [
        p
        for p in cur
        if not cur[p].witnessed and (p not in rec or rec[p].witnessed) and not waived(p)
    ]
    if cur_gaps > rec_gaps and unwaived_new_gaps:
        findings.append(f"gap-count-grew:{rec_gaps}->{cur_gaps}")
    return sorted(findings)


def _self_check():
    base = [Row("a", ("A",), "pure", True), Row("b", ("B",), "pure", False)]
    assert check_freshness(base, base) == []
    regressed = [Row("a", ("A",), "pure", False), base[1]]
    assert "witness-regressed:a" in check_freshness(base, regressed)
    assert (
        check_freshness(
            base, regressed, waivers=[("a", "2027-01-01")], today="2026-12-24"
        )
        == []
    )
    print("roc_conformance_freshness self-check ok")


if __name__ == "__main__":
    _self_check()
