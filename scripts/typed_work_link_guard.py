#!/usr/bin/env python3
"""#9441 CLI-12 work.link only, exact source spelling; typed endpoints, no alias/resolver invention, link kind declared, duplicate idempotent, unlink explicit, provenance recorded, dangling target refused."""


def evaluate(s):
    f = []
    if not s.get("exact_spelling_work_link"):
        f.append("spelling-not-exact")
    if not s.get("typed_source_and_target"):
        f.append("endpoint-untyped")
    if not s.get("link_kind_declared"):
        f.append("link-kind-undeclared")
    if not s.get("duplicate_link_idempotent"):
        f.append("duplicate-link-not-idempotent")
    if not s.get("unlink_explicit"):
        f.append("unlink-implicit")
    if not s.get("provenance_recorded"):
        f.append("provenance-missing")
    if not s.get("dangling_target_refused"):
        f.append("dangling-target-accepted")
    if s.get("alias_invented"):
        f.append("alias-invented")
    return f


OK = {
    "exact_spelling_work_link": True,
    "typed_source_and_target": True,
    "link_kind_declared": True,
    "duplicate_link_idempotent": True,
    "unlink_explicit": True,
    "provenance_recorded": True,
    "dangling_target_refused": True,
    "alias_invented": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "spelling-not-exact" in evaluate(dict(OK, exact_spelling_work_link=False))
    print("typed_work_link_guard self-check OK")


if __name__ == "__main__":
    _self_check()
