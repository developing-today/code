#!/usr/bin/env python3
"""id serve program host: programs as websites, declared web listener bindings, dynamic publication, file core preserved.

Bounded guard slice for developing-today/code#22378 (lane PA,
2026-12-24). validate(record) returns named findings; an empty list
means the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v is True


def _ok_1(v):
    return v is True


def _ok_2(v):
    return v is True


def _ok_3(v):
    return v is True


def _ok_4(v):
    return v is True


def _ok_5(v):
    return v is True


def _ok_6(v):
    return bool(v)


def _ok_7(v):
    return v is True


def validate(record):
    findings = []
    if not _ok_0(record.get("programs_as_websites")):
        findings.append("id serve hosts programs as websites, not only files")
    if not _ok_1(record.get("listener_bindings_declared")):
        findings.append("web listener bindings declared per program")
    if not _ok_2(record.get("dynamic_publication")):
        findings.append("dynamic publication runtime present")
    if not _ok_3(record.get("file_core_preserved")):
        findings.append("file-serving core preserved alongside program hosting")
    if not _ok_4(record.get("packaging_dependency_met")):
        findings.append("app packaging dependency satisfied before hosting")
    if not _ok_5(record.get("inventory_updated")):
        findings.append("inventory entry updated in the same pass")
    if not _ok_6(record.get("hosted_gate_named")):
        findings.append("hosted-edition gate named before hosted claim")
    if not _ok_7(record.get("tests_at_named_layer")):
        findings.append("tests at the layer the statement names")
    return findings


GOOD = {
    "programs_as_websites": True,
    "listener_bindings_declared": True,
    "dynamic_publication": True,
    "file_core_preserved": True,
    "packaging_dependency_met": True,
    "inventory_updated": True,
    "hosted_gate_named": "hosted editions",
    "tests_at_named_layer": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("id_serve_program_host_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
