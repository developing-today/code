#!/usr/bin/env python3
"""Seed entropy/reuse guard for the shared seeded-RNG package (#26099).

Migrating apps onto one RNG (earlier slices) does not help if they
seed it badly: a zero or tiny seed, the same seed reused across apps
or rounds, a constant seed, or a derivation that does not bind the
app and round makes every shuffle/deal predictable or correlated.
Pure stdlib; caller supplies seed rows.
"""

from __future__ import annotations

_MIN_BITS = 32


def _seed_value(seed):
    if isinstance(seed, bool):
        return None
    if isinstance(seed, int):
        return seed
    if isinstance(seed, str):
        s = seed.strip().lower()
        try:
            return int(s, 16) if s.startswith("0x") else int(s)
        except ValueError:
            return None
    return None


def check_seeds(rows):
    """rows: [{app, round, seed, derivation: [inputs], source?}].
    Returns sorted findings."""
    findings = []
    by_seed = {}
    for row in rows:
        app = row.get("app") or "<unnamed>"
        rnd = row.get("round")
        tag = f"{app}:{rnd}"
        seed = _seed_value(row.get("seed"))
        if seed is None:
            findings.append(f"unparsable-seed:{tag}")
        elif seed == 0:
            findings.append(f"zero-seed:{tag}")
        elif seed < 0:
            findings.append(f"negative-seed:{tag}")
        elif seed.bit_length() < _MIN_BITS:
            findings.append(f"low-entropy-seed:{tag}:{seed.bit_length()}bits")
        if seed:
            prior = by_seed.setdefault(seed, tag)
            if prior != tag:
                findings.append(f"seed-reuse:{tag}:first={prior}")
        derivation = [str(d) for d in row.get("derivation") or []]
        if row.get("source") == "constant" or not derivation:
            findings.append(f"constant-seed:{tag}")
        else:
            if "app" not in derivation:
                findings.append(f"derivation-missing-app:{tag}")
            if "round" not in derivation:
                findings.append(f"derivation-missing-round:{tag}")
    return sorted(findings)


def _self_check():
    good = [
        {
            "app": "cards",
            "round": 1,
            "seed": (1 << 63) + 7,
            "derivation": ["app", "round", "nonce"],
        }
    ]
    assert check_seeds(good) == []
    assert "zero-seed:cards:1" in check_seeds([dict(good[0], seed=0)])
    reused = good + [dict(good[0], app="dice")]
    assert any(f.startswith("seed-reuse:dice:1") for f in check_seeds(reused))
    print("rng_seed_entropy_guard self-check ok")


if __name__ == "__main__":
    _self_check()
