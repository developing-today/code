#!/usr/bin/env python3
"""LogDevice specification model (#27450).

Epoch transitions, copyset placement across failure domains with
graylist/blacklist wave retries, Last Known Good (LNG) progression.
"""


def epoch_transition(*, current, proposed, old_epoch_sealed):
    """Epochs only move forward, and only once the old epoch seals."""
    if proposed <= current:
        return False, "epoch must increase"
    if not old_epoch_sealed:
        return False, "old epoch not sealed; records may still land there"
    return True, "ok"


def place_copyset(nodes, *, copies, graylist=(), blacklist=()):
    """One copy per failure domain; blacklisted nodes never chosen.

    Graylisted nodes are last-resort (wave retry): used only when
    healthy nodes cannot fill distinct domains. Returns
    (copyset, wave) where wave 1 = healthy only, 2 = graylist used.
    """
    healthy = [
        n for n in nodes if n["name"] not in blacklist and n["name"] not in graylist
    ]
    gray = [n for n in nodes if n["name"] in graylist and n["name"] not in blacklist]
    for wave, pool in ((1, healthy), (2, healthy + gray)):
        chosen, domains = [], set()
        for n in pool:
            if n["domain"] in domains:
                continue
            chosen.append(n["name"])
            domains.add(n["domain"])
            if len(chosen) == copies:
                return chosen, wave
    return None, 0


def lng_advance(*, lng, stored, hole):
    """LNG advances only over a contiguous stored prefix.

    `stored` is the set of stored LSNs above lng; a hole (known
    missing LSN) caps progression below it regardless of later data.
    """
    nxt = lng
    while nxt + 1 in stored and (hole is None or nxt + 1 < hole):
        nxt += 1
    return nxt
