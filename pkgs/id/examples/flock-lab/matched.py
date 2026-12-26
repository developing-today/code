"""Run from the lab with python3 -I matched.py after a locked --features cpu build."""
# ABI boundary: native Python benchmark driver for the --features cpu binary;
# invokes no Wasm guest exports directly (src/pilot.rs and examples/feedback.rs
# drive ../roc-web-wasm/ABI.md `web_*` v1, distinct from ../roc-world/ABI.md).
import filecmp
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent
BINARY = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "release/id-flock"
PLAN = ROOT.parent / "flock-roc" / "migration.flock"
STORES = ["bevy", "hecs", "packed"]
CASES = [(10_000, 120), (100_000, 120), (1_000_000, 48)]
REPEATS = 6


def emit(**row):
    print(json.dumps(row, sort_keys=True, separators=(",", ":")), flush=True)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def trial(store, budget, scene, n, ticks, path):
    return json.loads(command(BINARY, "--sample", store, str(budget), scene, str(n),
                              str(ticks), path))


def summarize(raw, n, ticks):
    samples = raw.pop("ticks_ns")
    if len(samples) != ticks or any(len(x) != 4 or sum(x[:3]) != x[3] or x[3] <= 0 for x in samples):
        raise ValueError("invalid tick timers")
    totals = sorted(row[3] for row in samples)
    raw.update(
        first_ns=samples[0][3],
        switch_to_first_ns=raw["switch_ns"] + raw["cache_ns"] + samples[0][3],
        p50_ns=totals[math.ceil(.50 * ticks) - 1],
        p95_ns=totals[math.ceil(.95 * ticks) - 1],
        p99_ns=totals[math.ceil(.99 * ticks) - 1],
        sum_ns=[sum(column) for column in zip(*samples)],
        updates_s=round(n * ticks * 1e9 / sum(totals)),
    )
    return raw


def main():
    cpus = sorted(os.sched_getaffinity(0))
    if len(cpus) < 4:
        raise SystemExit("requires four available Linux CPUs")
    model = next((ln.partition(":")[2].strip() for ln in Path("/proc/cpuinfo").read_text().splitlines()
                  if ln.startswith("model name")), "unknown")
    quota = Path("/sys/fs/cgroup/cpu.max")
    emit(schema="id.flock.cpu/1", source=command("git", "rev-parse", "HEAD"),
         compiler=command("rustc", "-V"), os=platform.platform(), cpu=model,
         affinity=cpus[:4], cpu_max=quota.read_text().strip() if quota.exists() else None,
         repeats=REPEATS, seed=7, policy_sha256=sha(PLAN), lock_sha256=sha(ROOT / "Cargo.lock"),
         executable_sha256=sha(BINARY))
    try:
        with tempfile.TemporaryDirectory() as tmp:
            ref = Path(tmp) / "oracle"
            sample = Path(tmp) / "sample"
            for n, ticks in CASES:
                for scene in ("uniform", "cluster"):
                    os.sched_setaffinity(0, cpus[:1])
                    trial("oracle", 1, scene, n, ticks, ref)
                    if ref.stat().st_size != n * 16:
                        raise ValueError("incomplete reference")
                    digest = sha(ref)
                    for repeat in range(REPEATS):
                        # Each backend runs first, second and last twice per budget.
                        order = STORES[repeat % 3:] + STORES[:repeat % 3]
                        for budget in ([1, 2, 4] if repeat % 2 == 0 else [4, 2, 1]):
                            os.sched_setaffinity(0, cpus[:budget])
                            for store in order:
                                data = trial(store, budget, scene, n, ticks, sample)
                                filecmp.clear_cache()
                                if not filecmp.cmp(ref, sample, shallow=False):
                                    raise ValueError(f"state mismatch in {store} at {budget} CPUs")
                                sample.unlink()
                                emit(scene=scene, birds=n, ticks=ticks, cpus=budget,
                                     store=store, repeat=repeat, state_sha256=digest,
                                     **summarize(data, n, ticks))
                    ref.unlink()
    finally:
        os.sched_setaffinity(0, cpus)


if __name__ == "__main__":
    main()
