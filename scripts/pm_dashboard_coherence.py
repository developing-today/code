#!/usr/bin/env python3
"""PM dashboard coherence yardstick (#1184).

Drew's requirements, as checkable findings over a dashboard snapshot:
one single URL for all projects; quotas/usage, page health, and
needs-attention on it; remediate/triage actions (not read-only);
queued/next/blocked/done clear; hierarchy rollups above issue level;
topology documented on the dashboard.  The headline dishonesties from
the 2026-10-26 review are named findings, never rendered as truth:
attention showing 0 while the source carries NEEDS DREW items, a footer
claiming a publisher never published while it publishes, a board that is
mostly Done, fixture states wearing live badges, and pool items with no
Area.  A rejected/stale source must be bannered, not silently derived.
"""
import copy
import sys

REQUIRED_SECTIONS = ("quotas", "page_health", "needs_attention",
                     "queue_next", "blocked", "done_recently",
                     "hierarchy_rollups", "topology")
DONE_BOARD_RATIO = 0.8


def evaluate_dashboard(snapshot):
    """Return (coherent, findings) for a dashboard snapshot."""
    findings = []
    if not isinstance(snapshot, dict):
        return False, ["snapshot must be an object"]
    urls = snapshot.get("entry_urls")
    if not isinstance(urls, list) or len(urls) != 1:
        findings.append("exactly one entry URL is required")
    sections = snapshot.get("sections") or []
    for section in REQUIRED_SECTIONS:
        if section not in sections:
            findings.append(f"missing dashboard section: {section}")
    if snapshot.get("triage_actions") is not True:
        findings.append("dashboard is read-only; triage actions required")
    attention = snapshot.get("attention") or {}
    shown = attention.get("shown_needs_drew")
    source = attention.get("source_needs_drew")
    if isinstance(shown, int) and isinstance(source, int) and shown != source:
        findings.append(
            f"attention dishonesty: shows {shown} NEEDS DREW, "
            f"source carries {source}")
    if attention.get("source_rejected") and not attention.get("banner"):
        findings.append(
            "attention source rejected without a banner; "
            "derived-only must never read as authoritative")
    footer = snapshot.get("publisher_footer") or {}
    if footer.get("claims_never_published") and footer.get("publishes"):
        findings.append(
            "footer falsely claims the publisher never published")
    board = snapshot.get("board") or {}
    total, done = board.get("total_cards"), board.get("done_cards")
    if isinstance(total, int) and total > 0 and isinstance(done, int):
        if done / total > DONE_BOARD_RATIO:
            findings.append(
                f"board is a completion log: {done}/{total} cards Done")
    if snapshot.get("fixture_states_wear_live_badges"):
        findings.append("fixture states wear live badges")
    pool = snapshot.get("pool") or {}
    if pool.get("items_without_area"):
        findings.append(
            f"{pool['items_without_area']} pool items have no Area")
    freshness = snapshot.get("section_freshness") or {}
    for section in REQUIRED_SECTIONS:
        age = freshness.get(section)
        if age is None:
            findings.append(f"no freshness chip for section: {section}")
        elif isinstance(age, (int, float)) and age > 24:
            findings.append(f"section {section} is stale ({age}h)")
    return not findings, findings


def example_snapshot():
    return {
        "entry_urls": ["https://pm.example/"],
        "sections": list(REQUIRED_SECTIONS),
        "triage_actions": True,
        "attention": {"shown_needs_drew": 3, "source_needs_drew": 3,
                      "source_rejected": False, "banner": False},
        "publisher_footer": {"claims_never_published": False,
                             "publishes": True},
        "board": {"total_cards": 107, "done_cards": 40},
        "fixture_states_wear_live_badges": False,
        "pool": {"items_without_area": 0},
        "section_freshness": {s: 1 for s in REQUIRED_SECTIONS},
    }


def main():
    ok, findings = evaluate_dashboard(example_snapshot())
    assert ok and not findings, findings
    bad = example_snapshot()
    bad["attention"] = {"shown_needs_drew": 0, "source_needs_drew": 11,
                        "source_rejected": True, "banner": False}
    ok, findings = evaluate_dashboard(bad)
    assert not ok and len(findings) == 2, findings
    print("pm_dashboard_coherence self-check ok")


if __name__ == "__main__":
    main()
