#!/usr/bin/env python3
"""Shared threat-list feed policy (#22169, IDEA-0113).

Versioned signed feeds (FeedHead/FeedDelta) that clients subscribe to
and can override locally. Pure policy core:

- A head is accepted only with a monotonic version, a non-empty
  publisher, a signature marker, and canonicalised subjects
  (casefolded, whitespace-trimmed, no empty/duplicate subjects).
- A delta applies only on top of the exact base version it names;
  gaps and replays are refused, never partially applied.
- Reason codes come from a closed set; unknown codes refuse the
  whole delta (fail closed, no silent dropping).
- Local overrides win over feed entries in both directions
  (allow-overrides unblock, block-overrides add), and an override
  never mutates the feed state itself.
Signature verification and transport remain host wiring on #22169;
here `signed` is the caller's verified-signature attestation.
"""

import sys

REASON_CODES = frozenset(
    {
        "spam",
        "phishing",
        "malware",
        "impersonation",
        "harassment",
        "scam",
        "compromised",
        "policy",
    }
)


def canonical_subject(subject):
    if not isinstance(subject, str):
        raise ValueError("subject must be a string")
    canon = " ".join(subject.split()).casefold()
    if not canon:
        raise ValueError("empty subject")
    return canon


def _check_entries(entries):
    seen = set()
    out = {}
    for subject, reason in entries:
        canon = canonical_subject(subject)
        if canon in seen:
            raise ValueError("duplicate subject %r" % canon)
        if reason not in REASON_CODES:
            raise ValueError("unknown reason code %r" % (reason,))
        seen.add(canon)
        out[canon] = reason
    return out


class Feed:
    def __init__(self, publisher, version, entries, signed):
        if not publisher or not isinstance(publisher, str):
            raise ValueError("publisher required")
        if not isinstance(version, int) or version < 1:
            raise ValueError("version must be a positive int")
        if signed is not True:
            raise ValueError("unsigned feed head refused")
        self.publisher = publisher
        self.version = version
        self.entries = _check_entries(entries)

    def apply_delta(self, base_version, new_version, adds, removes, signed):
        """Return a new Feed; refuse gaps/replays/unsigned atomically."""
        if signed is not True:
            raise ValueError("unsigned delta refused")
        if base_version != self.version:
            raise ValueError(
                "delta base %r != current %r (gap or replay)"
                % (base_version, self.version)
            )
        if not isinstance(new_version, int) or new_version <= self.version:
            raise ValueError("delta version must advance monotonically")
        entries = dict(self.entries)
        for subject in removes:
            entries.pop(canonical_subject(subject), None)
        entries.update(_check_entries(adds))
        return Feed(self.publisher, new_version, sorted(entries.items()), True)

    def verdict(self, subject, overrides=None):
        """overrides: {subject: 'allow'|'block'}. Local wins both ways."""
        canon = canonical_subject(subject)
        overrides = overrides or {}
        local = {canonical_subject(k): v for k, v in overrides.items()}
        if canon in local:
            if local[canon] not in ("allow", "block"):
                raise ValueError("override must be allow or block")
            return local[canon], "local-override"
        if canon in self.entries:
            return "block", self.entries[canon]
        return "allow", "not-listed"


def self_check():
    feed = Feed("pub", 1, [("Bad Actor", "spam")], signed=True)
    assert feed.verdict("bad actor") == ("block", "spam")
    assert feed.verdict("bad actor", {"Bad Actor": "allow"})[0] == "allow"
    feed2 = feed.apply_delta(1, 2, [("x", "scam")], ["bad actor"], True)
    assert feed2.verdict("bad actor")[0] == "allow"
    assert feed.verdict("bad actor")[0] == "block"  # original untouched
    print("threat_list_feed self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
