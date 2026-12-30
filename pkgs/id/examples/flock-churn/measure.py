"""Run with python3 -I measure.py and redirect stdout to NDJSON. No arguments."""
# ABI boundary: native CLI benchmark harness emitting NDJSON for summarize.py;
# invokes no Wasm guest exports from ../roc-world/ABI.md (`plaza_*`, v1)
# or ../roc-web-wasm/ABI.md (`web_*`, v1).

import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys


def capture(*argv):
    return subprocess.check_output(argv, text=True).strip()


def measure():
    # Keep the sampler and executable on one logical Linux CPU.
    logical = min(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {logical})
    model = next(
        line.split(":", 1)[1].strip()
        for line in Path("/proc/cpuinfo").read_text().splitlines()
        if line.startswith("model name")
    )
    exe = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/id-flock-churn"
    print(json.dumps({
        "revision": capture("git", "rev-parse", "HEAD"),
        "host": platform.system(),
        "cpu": model,
        "logical": logical,
        "compiler": capture("rustc", "-V"),
        "binary_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "lock_sha256": hashlib.sha256(Path("Cargo.lock").read_bytes()).hexdigest(),
        "fields_ns": ["apply", "update", "query", "export_sorted", "export_dense"],
    }), flush=True)
    names = ["table", "sparse", "shipyard", "flecs"]
    for n in (1000, 10000):
        for rate in (0, 1, 10):
            for groups in (2, 8, 32):
                for trial in range(len(names)):
                    for kind in names[trial:] + names[:trial]:
                        sample = json.loads(capture(exe, kind, str(n), str(rate), str(groups)))
                        ticks = sample["tick_ns"]
                        if (
                            len(ticks) != 120
                            or any(len(tick) != 5 or any(t < 0 for t in tick) for tick in ticks)
                            or sample["accepted"] != n
                            or sample["host"] != kind
                            or sample["replace_percent"] != rate
                            or sample["groups"] != groups
                            or sample["workers"] != 1
                            or not sample["peak_kib"]
                        ):
                            raise ValueError("incomplete or unexpected sample")
                        # Nearest-rank p95 with 120 observations falls on item 114.
                        phases = list(zip(*ticks, strict=True))
                        phases.append([sum(t) for t in ticks])
                        sample["median_ns"] = [statistics.median(v) for v in phases]
                        sample["p95_ns"] = [sorted(v)[113] for v in phases]
                        sample["trial"] = trial
                        print(json.dumps(sample, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: python3 -I measure.py")
    measure()
