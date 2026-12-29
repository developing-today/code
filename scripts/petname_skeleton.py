#!/usr/bin/env python3
"""Petname confusable-skeleton anti-mimicry policy (#22210, IDEA-0146).

Local petnames are compared by a UTS #39-style skeleton, not by eye:
NFKD-normalize, strip combining marks and default-ignorable/format
characters, casefold, and fold a small table of common confusables
(Cyrillic/Greek look-alikes, digit/letter swaps, rn->m, cl->d) to a
canonical form. Two petnames whose skeletons collide are mimicry,
even if the raw strings differ; the same person re-using their own
petname is not. Registration is refused on skeleton collision with
a *different* subject, and empty/overlong/control-bearing names are
refused outright. Pure policy core; host wiring (petname store, UI
warning) remains on #22210.
"""

import sys
import unicodedata

MAX_LEN = 64
CONFUSABLES = {
    "\u0430": "a",
    "\u0435": "e",
    "\u043e": "o",
    "\u0440": "p",
    "\u0441": "c",
    "\u0445": "x",
    "\u0443": "y",
    "\u0456": "i",
    "\u0458": "j",
    "\u0455": "s",
    "\u04bb": "h",
    "\u03bf": "o",
    "\u03b1": "a",
    "\u03b5": "e",
    "\u03b9": "i",
    "\u03ba": "k",
    "\u03bd": "v",
    "\u03c1": "p",
    "\u03c4": "t",
    "\u03c7": "x",
    "0": "o",
    "1": "l",
    "3": "e",
    "5": "s",
    "8": "b",
    "\u2113": "l",
    "\u0131": "i",
    "\u00f8": "o",
    "\u0111": "d",
    "\u0142": "l",
    "\u00e6": "ae",
    "\u0153": "oe",
    "\u00df": "ss",
}
SEQUENCES = (("rn", "m"), ("cl", "d"), ("vv", "w"))


def skeleton(name):
    if not isinstance(name, str):
        raise ValueError("petname must be a string")
    decomposed = unicodedata.normalize("NFKD", name)
    kept = []
    for ch in decomposed:
        cat = unicodedata.category(ch)
        if cat in ("Mn", "Me", "Cf") or ch in "\u200b\u200c\u200d\ufeff\u00ad":
            continue
        kept.append(ch)
    folded = "".join(kept).casefold()
    folded = "".join(CONFUSABLES.get(ch, ch) for ch in folded)
    folded = " ".join(folded.split())
    for src, dst in SEQUENCES:
        folded = folded.replace(src, dst)
    return folded


def validate(name):
    """Return list of refusal reasons (empty = registrable form)."""
    reasons = []
    if not isinstance(name, str) or not name.strip():
        return ["empty petname"]
    if len(name) > MAX_LEN:
        reasons.append("petname over %d chars" % MAX_LEN)
    if any(unicodedata.category(ch) == "Cc" for ch in name):
        reasons.append("petname contains control characters")
    if not skeleton(name):
        reasons.append("petname skeleton is empty (only marks/format chars)")
    return reasons


def check_registration(name, subject, existing):
    """existing: iterable of (petname, subject). Returns (ok, reasons).

    A skeleton collision with a different subject is mimicry and is
    refused; re-registering one's own petname (even respelled to the
    same skeleton) is allowed.
    """
    reasons = validate(name)
    if reasons:
        return False, reasons
    mine = skeleton(name)
    for other_name, other_subject in existing:
        if other_subject != subject and skeleton(other_name) == mine:
            reasons.append(
                "skeleton %r collides with existing petname %r of another subject"
                % (mine, other_name)
            )
    return not reasons, reasons


def self_check():
    assert skeleton("Alice") == skeleton("\u0410lice")  # Cyrillic A
    assert skeleton("rnodern") == skeleton("modern")
    assert skeleton("Caf\u00e9") == "cafe"
    ok, _ = check_registration("Alice", "s1", [("Alice", "s1")])
    assert ok
    ok, reasons = check_registration("\u0410lice", "s2", [("Alice", "s1")])
    assert not ok and reasons
    print("petname_skeleton self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
