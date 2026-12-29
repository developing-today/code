"""Measure three rotated repetitions and retain every invocation as JSON."""
from __future__ import annotations
# ABI boundary: native benchmark harness running release `id-flock` across ECS backends
# on ../flock-roc/migration.flock; invokes no Wasm guest exports from
# ../roc-world/ABI.md (`plaza_*`, v1) or ../roc-web-wasm/ABI.md (`web_*`, v1).

import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parent
BACKENDS = ("bevy", "hecs", "packed", "parallel")
PLAN = ROOT.parent / "flock-roc" / "migration.flock"
BINARY = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "release" / ("id-flock.exe" if os.name == "nt" else "id-flock")


def capture(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT).strip()


def cpu():
    source = Path("/proc/cpuinfo")
    if source.is_file():
        for line in source.read_text().splitlines():
            if line.startswith("model name"):
                return line.partition(":")[2].strip()
    return platform.processor() or "unknown"


def main():
    if len(sys.argv) != 1:
        raise SystemExit("usage: python3 measure.py")
    config = {
        "schema": "id.flock.measurements/1",
        "source": capture("git", "rev-parse", "HEAD"),
        "compiler": capture("rustc", "-V"),
        "os": platform.platform(),
        "cpu": cpu(),
        "logical_cpus": os.cpu_count(),
        "rayon_threads": int(os.environ.setdefault("RAYON_NUM_THREADS", "4")),
        "policy_sha256": hashlib.sha256(PLAN.read_bytes()).hexdigest(),
        "lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
        "seed": 7,
    }
    print(json.dumps(config, sort_keys=True), flush=True)
    for birds, ticks in [(10_000, 120), (100_000, 120), (1_000_000, 48)]:
        args = (BINARY, "--birds", str(birds), "--ticks", str(ticks), "--plan", PLAN)
        # Compare complete canonical state, before the single-backend timed samples.
        checks = capture(*args).splitlines()
        if not checks or checks[-1] != "exact_final_state=equal":
            raise SystemExit("comparison failed")
        digest = checks[1].split("fingerprint=")[-1]
        samples = {key: [] for key in BACKENDS}
        for round_no in range(3):
            for backend in BACKENDS[round_no:] + BACKENDS[:round_no]:
                fields = dict(part.split("=", 1) for part in capture(*args, "--backend", backend).split())
                if fields["fingerprint"] != digest:
                    raise SystemExit(f"unexpected replay for {backend}")
                samples[backend].append([int(fields["updates_s"]), float(fields["p50_ms"]),
                                         float(fields["p95_ms"])])
        for name, rows in samples.items():
            print(json.dumps({
                "backend": name,
                "birds": birds,
                "ticks": ticks,
                "fingerprint": digest,
                "samples_updates_s_p50_ms_p95_ms": rows,
                "median_updates_s": statistics.median(r[0] for r in rows),
                "minimum_updates_s": min(r[0] for r in rows),
                "median_p95_ms": statistics.median(r[2] for r in rows),
            }, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()

