#!/usr/bin/env python3
"""Rebuild-commit provenance contract guard (#12520).

pm-git-sync slices landed today covered divergence, ALERT markers,
quarantine, and porcelain parsing. This guard names the rebuild
commit itself: a file-changing rebuild that does not record its
source revision, a dirty source tree baked into the commit, generated
files changed with no source change behind them, a bot commit under
a human identity (or the reverse), and a rejected push reported as
landed.
"""


def evaluate(snap):
    findings = []
    if snap.get("files_changed") and not snap.get("source_rev_recorded"):
        findings.append("source-rev-unrecorded")
    if snap.get("source_dirty"):
        findings.append("dirty-source-baked-in")
    if snap.get("generated_changed") and not snap.get("source_changed"):
        findings.append("generated-without-source-change")
    author = snap.get("author_kind")
    expected = snap.get("expected_author_kind")
    if author and expected and author != expected:
        findings.append("author-identity-mismatch")
    if snap.get("push_rejected") and snap.get("reported_landed"):
        findings.append("rejected-push-reported-landed")
    if snap.get("files_changed") and not snap.get("rebuild_marker"):
        findings.append("rebuild-marker-missing")
    return findings


def _self_check():
    ok = {
        "files_changed": True,
        "source_rev_recorded": True,
        "generated_changed": True,
        "source_changed": True,
        "author_kind": "bot",
        "expected_author_kind": "bot",
        "rebuild_marker": True,
    }
    assert evaluate(ok) == []
    assert "dirty-source-baked-in" in evaluate(dict(ok, source_dirty=True))
    print("rebuild_commit_provenance_guard self-check OK")


if __name__ == "__main__":
    _self_check()
