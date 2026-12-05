#!/usr/bin/env python3
"""Mergeable statistics rollup oracle (code#9399 D3-S5, issue #20124).

Stdlib-only exact oracle and mergeable rollup model, ported from the
preserved design-mill prototype at PR #19507 head
c258fd7bb5ab82c85fea50f14bce9492a984c0cd
(doc/2026-11-13T09-26-00Z_design_pool_effort_system/research/prototypes/stats_rollup_oracle.py).

This module is the independent test oracle for D3-S9's future production
rollup. It is deliberately independent of live route/session data, DuckDB,
provider calls, AA price files, and the production exporter/rollup.

Model: each (hour, group) cell keeps a mergeable partial state (count, sum,
min, max, Welford mean/M2 merged with Chan's formula, a DDSketch-style
log-bucket histogram with relative error ALPHA, and an exact value-count
map used for mode). Hour cells merge into day cells; merge is commutative
and associative, which the companion runner
(test_stats_rollup_oracle.py) checks against the exact oracle.

Oracle: exact per-(day, group) statistics computed directly from the raw
samples. Quantile definition (oracle and sketch use the same rank rule):
nearest rank, the ceil(q*n)-th smallest sample. Sample stddev uses n-1.
Mode ties break to the smaller value.
"""
import json
import math
from collections import Counter

ALPHA = 0.01
GAMMA = (1 + ALPHA) / (1 - ALPHA)
LOG_GAMMA = math.log(GAMMA)
N_EVENTS = 8000
HOURS = 48
PROVIDERS = {
    "deepseek": ("ds-1107", 5.2),
    "luna": ("luna-6", 5.6),
    "openai": ("gpt-mini", 4.9),
    "haiku": ("haiku-5.5", 6.1),
}
EFFORTS = ["low", "medium", "high"]
EFFORT_SHIFT = {"low": 0.0, "medium": 0.15, "high": 0.35}
POOLS = ["workhorse", "limited", "speed"]
QUANTILES = {"q1": 0.25, "median": 0.5, "q3": 0.75, "p90": 0.90, "p99": 0.99, "p999": 0.999}
P999_MIN_SAMPLES = 1000


def gen_events(rng):
    events = []
    provs = list(PROVIDERS)
    for _ in range(N_EVENTS):
        prov = rng.choice(provs)
        model, mu = PROVIDERS[prov]
        effort = rng.choice(EFFORTS)
        pool = rng.choice(POOLS)
        hour = rng.randrange(HOURS)
        ms = max(1, round(rng.lognormvariate(mu + EFFORT_SHIFT[effort], 0.6)))
        events.append({
            "hour": hour, "day": hour // 24, "provider": prov, "model": model,
            "effort": effort, "pool": pool, "ms": ms,
        })
    return events


def group_key(e):
    return (e["provider"], e["model"], e["effort"], e["pool"])


def bucket_index(x):
    return math.ceil(math.log(x) / LOG_GAMMA)


def bucket_value(i):
    return 2 * GAMMA ** i / (GAMMA + 1)


def nearest_rank(sorted_vals, q):
    n = len(sorted_vals)
    return sorted_vals[max(1, math.ceil(q * n)) - 1]


def oracle_stats(vals):
    """Exact statistics from raw samples: the oracle every rollup is judged against."""
    s = sorted(vals)
    n = len(s)
    total = sum(s)
    mean = total / n
    var = sum((x - mean) ** 2 for x in s) / (n - 1) if n > 1 else None
    counts = Counter(s)
    top = max(counts.values())
    out = {
        "count": n, "sum": total, "mean": mean, "min": s[0], "max": s[-1],
        "stddev": math.sqrt(var) if var is not None else None,
        "mode": min(v for v, c in counts.items() if c == top),
    }
    for name, q in QUANTILES.items():
        out[name] = nearest_rank(s, q)
    out["iqr"] = out["q3"] - out["q1"]
    return out


class State:
    """Mergeable partial rollup state for one cell."""
    __slots__ = ("n", "sum", "min", "max", "mean", "m2", "hist", "vals")

    def __init__(self):
        self.n = 0
        self.sum = 0
        self.min = None
        self.max = None
        self.mean = 0.0
        self.m2 = 0.0
        self.hist = Counter()
        self.vals = Counter()

    def add(self, x):
        self.n += 1
        self.sum += x
        self.min = x if self.min is None else min(self.min, x)
        self.max = x if self.max is None else max(self.max, x)
        delta = x - self.mean
        self.mean += delta / self.n
        self.m2 += delta * (x - self.mean)
        self.hist[bucket_index(x)] += 1
        self.vals[x] += 1


def merge(a, b):
    """Chan et al. parallel combination of two partial states; returns a new State."""
    m = State()
    m.n = a.n + b.n
    if m.n == 0:
        return m
    m.sum = a.sum + b.sum
    m.min = b.min if a.min is None else (a.min if b.min is None else min(a.min, b.min))
    m.max = b.max if a.max is None else (a.max if b.max is None else max(a.max, b.max))
    if a.n and b.n:
        delta = b.mean - a.mean
        m.mean = a.mean + delta * b.n / m.n
        m.m2 = a.m2 + b.m2 + delta * delta * a.n * b.n / m.n
    else:
        src = a if a.n else b
        m.mean, m.m2 = src.mean, src.m2
    m.hist = a.hist + b.hist
    m.vals = a.vals + b.vals
    return m


def state_stats(st):
    """Statistics read back from a (possibly merged) partial state."""
    n = st.n
    counts = st.vals
    top = max(counts.values())
    out = {
        "count": n, "sum": st.sum, "min": st.min, "max": st.max,
        "mean": st.sum / n,
        "stddev": math.sqrt(st.m2 / (n - 1)) if n > 1 else None,
        "mode": min(v for v, c in counts.items() if c == top),
    }
    for name, q in QUANTILES.items():
        rank = max(1, math.ceil(q * n))
        cum = 0
        for i in sorted(st.hist):
            cum += st.hist[i]
            if cum >= rank:
                out[name] = bucket_value(i)
                break
    out["iqr"] = out["q3"] - out["q1"]
    return out


def state_bytes(st):
    return len(json.dumps({
        "n": st.n, "sum": st.sum, "min": st.min, "max": st.max,
        "mean": st.mean, "m2": st.m2,
        "hist": {str(k): v for k, v in st.hist.items()},
        "vals": {str(k): v for k, v in st.vals.items()},
    }, separators=(",", ":")))
