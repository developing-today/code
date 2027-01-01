"""Pair a physical ARM64 Chromium capture with the same native workload (#32784).

Usage: arm64.py OUTPUT --physical or arm64.py --help (-h).
--physical asserts a physical ARM64 desktop outside a VM, container or CI.
#3352: parse the entire invocation before any measurement, subprocess or write.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import time

VM = Path(__file__).resolve().parents[1]
ENGINES = {
    "wasmtime-aot": ("wasmtime", "-cranelift-aot"),
    "wasmtime-interp": ("wasmtime", "-pulley"),
    "wasmi": ("wasmi", "-interpreter"),
}


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def verify_pair(browser: dict, native: dict, summary: dict, trends: dict, revision: str, pinned: dict) -> None:
    """Reject a mismatched pair even if the two strict suites pass separately."""
    require(re.fullmatch(r"[a-f0-9]{40}", revision) is not None, "invalid commit")
    env = browser["environment"]
    require(env["gitRevision"] == revision == trends["revision"], "stale capture")
    require(env["osKernel"].endswith(" arm64"), "wrong host architecture")
    require("unknown" not in env["hardwareModel"].lower(), "unidentified CPU")
    require(trends["target"] == "desktop-arm64", "missing desktop trend")
    require(len(trends["firstPlayableMs"]) == 5, "wrong trend sample count")
    require(summary["frames"] == 120 and summary["reps"] == 5, "wrong native workload")
    for key, field in (("guestHash", "fixtureDigest"), ("inputHash", "inputStreamHash"),
                       ("expected", "expectedFinalDigest")):
        require(trends[key] == pinned[field], f"wrong trend {key}")
    for key, field in (("guestHash", "fixtureDigest"), ("inputStreamHash", "inputStreamHash"),
                       ("expectedFinalDigest", "expectedFinalDigest")):
        require(summary[key] == pinned[field], f"wrong native {key}")
    require(summary["v8Reference"]["finalDigest"] == pinned["expectedFinalDigest"], "wrong V8 state")
    rows = native["results"]
    require(len(rows) == len(ENGINES) and {r["target"]["tier"] for r in rows} == set(ENGINES),
            "missing or duplicate native engine")
    require(set(summary["engines"]) == set(ENGINES), "incomplete native summary")
    for row in [browser, *rows]:
        target, host, work = row["target"], row["environment"], row["workload"]
        require(row["status"] == "ok" and row["budget"]["passed"] is True, "failed budget")
        require(row["repetitions"] == 5 and len(row["p95SamplesMs"]) == 5, "invalid repetitions")
        require(target["guestHash"] == pinned["fixtureDigest"], "wrong guest")
        require(target["supportedMode"] == "full", "degraded run")
        for key in ("hardwareModel", "osKernel", "cpuCount", "memoryBytes"):
            require(host[key] == env[key], f"different {key}")
        require(len(host["gitRevision"]) >= 7 and revision.startswith(host["gitRevision"]), "wrong revision")
        for key in ("systemId", "profileId", "fixtureDigest", "seed", "inputStreamHash", "expectedFinalDigest"):
            require(work[key] == pinned[key], f"wrong {key}")
        require(work["actualFinalDigest"] == pinned["expectedFinalDigest"], "wrong final state")
        require(work["frameCount"] == work["ticksExecuted"] == 120 and work["ticksSkipped"] == 0,
                "incomplete input stream")
        if row is browser:
            require(work["id"] == "wasm4-micro-wasm-canvas", "wrong browser workload")
            require((target["tier"], target["isolation"], target["locality"], target["runtimeName"]) ==
                    ("browser-wasm", "physical", "offline", "Chromium"), "wrong browser")
        else:
            require(work["id"] == "wasm4-micro-wasm", "wrong native workload")
            require(target["isolation"] == "isolated" and target["locality"] == "native", "wrong native scope")
            name, suffix = ENGINES[target["tier"]]
            details = summary["engines"][target["tier"]]
            require(target["runtimeName"] == name and target["runtimeVersion"].endswith(suffix),
                    "wrong native implementation")
            require(details["runtimeVersion"] == target["runtimeVersion"] and
                    details["p95SamplesMs"] == row["p95SamplesMs"], "stale native summary")


def output(*cmd: str, cwd: Path = VM) -> str:
    return subprocess.check_output(cmd, text=True, cwd=cwd).strip()


def read(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def sensors() -> dict:
    return json.loads(output("node", "--input-type=module", "-e",
                             'import { sensors } from "./resources.mjs"; console.log(JSON.stringify(sensors()))'))


def measure(cmd: list[str], path: Path) -> int:
    from resource import RUSAGE_CHILDREN, getrusage

    # Scope covers the child command and reaped descendants. Keep the
    # observation calls outside the interval and preserve failed attempts.
    before = sensors()
    start = getrusage(RUSAGE_CHILDREN)
    t0 = time.monotonic_ns()
    result = subprocess.run(cmd, check=False)
    elapsed = time.monotonic_ns() - t0
    end = getrusage(RUSAGE_CHILDREN)
    metrics = {
        "schema": "id.arm64-command/v1", "exitCode": result.returncode,
        "elapsedNs": elapsed, "childUserSeconds": end.ru_utime - start.ru_utime,
        "childSystemSeconds": end.ru_stime - start.ru_stime,
        "before": before, "after": sensors(),
    }
    path.write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    return result.returncode


def main() -> int:
    args = sys.argv[1:]
    if args in (["--help"], ["-h"]):
        print(__doc__)
        return 0
    if len(args) != 2 or not args[0] or args[0].startswith("-") or args[1] != "--physical":
        print(f"Unexpected arguments {args!r}\n{__doc__}", file=sys.stderr)
        return 2
    directory = Path(args[0]).resolve()
    require(not os.getenv("CI") and platform.machine() in {"arm64", "aarch64"}, "requires physical ARM64")
    require(output("node", "-p", "process.arch") == "arm64", "requires native Node")
    require(output("git", "status", "--porcelain") == "", "clean checkout required")
    revision = output("git", "rev-parse", "HEAD")
    binary = directory / "native/release/vm-native-compare"
    require(binary.is_file(), "build the native runner first")
    out = directory / "capture"
    out.mkdir()
    checks = {
        "desktop-arm64": ["node", str(VM / "device/measure.mjs"), "desktop-arm64", str(out), "--physical"],
        "native": ["node", str(VM / "native-compare/run_native_compare.mjs"), "--bin", str(binary),
                   "--workdir", str(out / "work"), "--frames", "120", "--reps", "5",
                   "--out", str(out / "native.json"), "--comparison-out", str(out / "native-summary.json")],
    }
    failed = False
    for name, cmd in checks.items():
        code = measure(cmd, out / f"{name}-resources.json")
        result = out / f"{name}.json"
        if not result.is_file():
            raise ValueError(f"missing {name} measurement (exit {code})")
        with (out / f"{name}-strict.txt").open("w", encoding="utf-8") as log:
            validation = subprocess.run(
                [sys.executable, str(VM / "check_regression.py"), "--results", str(result),
                 "--baseline", str(VM / "baselines.json"), "--thresholds", str(VM / "alerting-thresholds.json"),
                 "--strict-budgets"], stdout=log, stderr=subprocess.STDOUT, check=False,
            )
        print(name, "runner", code, "strict", validation.returncode)
        failed |= code != 0 or validation.returncode != 0
    if failed:
        return 1
    pin = next(r["workload"] for r in read(VM / "baselines.json")["results"]
               if r["workload"]["id"] == "wasm4-micro-wasm" and r["workload"]["frameCount"] == 120)
    verify_pair(read(out / "desktop-arm64.json"), read(out / "native.json"), read(out / "native-summary.json"),
                read(out / "desktop-arm64-trends.json"), revision, pin)
    print("Matched Chromium, Cranelift, Pulley and Wasmi", revision, pin["inputStreamHash"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
