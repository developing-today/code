"""Summarize the benchmark stream on stdin. No command line arguments."""

from collections import defaultdict
import json
from statistics import median
import sys


def summarize(stream):
    header = json.loads(next(stream))
    groups = defaultdict(list)
    for line in stream:
        sample = json.loads(line)
        groups[(sample["accepted"], sample["replace_percent"], sample["host"])].append(sample)
    if len(groups) != 24:
        sys.exit("expected two sizes, three rates and four stores")
    print(header)
    for n in (1000, 10000):
        for rate in (0, 1, 10):
            for kind in ("table", "sparse", "shipyard", "flecs"):
                group = groups[(n, rate, kind)]
                if sorted(g["trial"] for g in group) != list(range(4)):
                    sys.exit("incomplete trials")
                if any(len(g["median_ns"]) != 6 or len(g["p95_ns"]) != 6 for g in group):
                    sys.exit("sample does not contain both export strategies")
                total = [g["median_ns"][-1] for g in group]
                us = [median(g["build_ns"] for g in group)]
                us.extend(median(v) for v in zip(*(g["median_ns"] for g in group), strict=True))
                us.extend([median(g["p95_ns"][-1] for g in group), min(total), max(total)])
                rss = median(g["peak_kib"] for g in group)
                print(n, rate, kind, *(round(v / 1000, 2) for v in us), rss)


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: python3 -I summarize.py < samples.ndjson")
    summarize(sys.stdin)
