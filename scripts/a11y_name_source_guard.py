#!/usr/bin/env python3
"""Accessible-name source guard (#22028).

Name precedence: aria-labelledby > aria-label > native label/text > title.
A source that is present but has no visible text (empty, whitespace, or
control/BiDi/format-only) must fall through to the next source with a
finding, never yield an empty accessible name. Duplicate ids make a
labelledby reference ambiguous; a missing target is a finding, not a
silent empty contribution. Title-only names are weak and flagged.
"""

import unicodedata

_INVISIBLE = {"Cc", "Cf", "Cs", "Co", "Cn", "Zl", "Zp"}


def visible(text):
    if not isinstance(text, str):
        return ""
    kept = "".join(c for c in text if unicodedata.category(c) not in _INVISIBLE)
    return " ".join(kept.split())


def resolve_name(el, by_id):
    """Return (name, source, findings). by_id maps id -> list of elements."""
    findings = []
    refs = el.get("aria_labelledby") or []
    if refs:
        parts = []
        for ref in refs:
            targets = by_id.get(ref) or []
            if not targets:
                findings.append(f"missing-labelledby-target:{ref}")
            elif len(targets) > 1:
                findings.append(f"ambiguous-labelledby-target:{ref}")
            else:
                parts.append(visible(targets[0].get("text", "")))
        name = " ".join(p for p in parts if p)
        if name:
            return name, "aria-labelledby", findings
        findings.append("empty-source-fallthrough:aria-labelledby")
    for source, key in (
        ("aria-label", "aria_label"),
        ("native", "text"),
        ("title", "title"),
    ):
        raw = el.get(key)
        if raw is None:
            continue
        name = visible(raw)
        if name:
            if source == "title":
                findings.append("title-only-name")
            return name, source, findings
        findings.append(f"empty-source-fallthrough:{source}")
    return "", "none", findings


def audit(elements):
    by_id = {}
    for el in elements:
        if el.get("id"):
            by_id.setdefault(el["id"], []).append(el)
    findings = []
    for eid, group in by_id.items():
        if len(group) > 1:
            findings.append(f"duplicate-id:{eid}")
    for el in elements:
        if not el.get("interactive"):
            continue
        name, _source, found = resolve_name(el, by_id)
        findings.extend(found)
        if not name:
            findings.append(
                f"unnamed-interactive:{el.get('id') or el.get('role') or '?'}"
            )
    return findings


def _self_check():
    els = [
        {"id": "b", "interactive": True, "aria_label": "Save"},
        {"id": "lbl", "text": "Open"},
    ]
    assert audit(els) == []
    print("a11y_name_source_guard self-check ok")


if __name__ == "__main__":
    _self_check()
