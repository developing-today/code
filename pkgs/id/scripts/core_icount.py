#!/usr/bin/env python3
"""Instruction-count regression gate for id-core CPU hot paths (#23063).

Builds the id-core `core_icount` bench binary, runs each workload under
`valgrind --tool=cachegrind --cache-sim=no`, subtracts the `noop` run (input
setup and process start-up), and compares the result with the committed
baseline. Instruction counts for a given binary move by well under 1% between
runs, so a shared CI runner can hold them to 2%; wall time cannot.

Argument contract: every argument is parsed before any subprocess runs, and
unknown flags exit with code 2.

Usage (from pkgs/id, inside `nix develop`):
  scripts/core_icount.py --check            # exit 1 on a regression
  scripts/core_icount.py --write            # rewrite the baseline
  scripts/core_icount.py --check --json     # machine-readable report

Options:
  --threshold <percent>   regression tolerance (default 2.0)
  --binary <path>         use a prebuilt core_icount binary instead of cargo
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ID_ROOT = Path(__file__).resolve().parents[1]
BASELINE = ID_ROOT / "crates" / "id-core" / "benches" / "core-icount-baseline.json"
IREFS_RE = re.compile(r"I\s+refs:\s+([\d,]+)")
FORMAT_VERSION = 1


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="compare with the baseline; exit 1 on a regression",
    )
    mode.add_argument(
        "--write", action="store_true", help="measure and rewrite the baseline"
    )
    parser.add_argument(
        "--threshold", type=float, default=2.0, help="regression tolerance in percent"
    )
    parser.add_argument("--binary", type=Path, help="prebuilt core_icount binary")
    parser.add_argument("--json", action="store_true", help="print the report as JSON")
    args = parser.parse_args(argv)
    if args.threshold < 0:
        parser.error("--threshold must not be negative")
    return args


def build_binary() -> Path:
    cmd = [
        "cargo",
        "bench",
        "--locked",
        "-p",
        "id-core",
        "--bench",
        "core_icount",
        "--no-run",
        "--message-format=json",
    ]
    proc = subprocess.run(cmd, cwd=ID_ROOT, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
        raise SystemExit(f"core_icount: cargo build failed ({proc.returncode})")
    for line in proc.stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        target = message.get("target", {})
        if (
            message.get("reason") == "compiler-artifact"
            and target.get("name") == "core_icount"
            and message.get("executable")
        ):
            return Path(message["executable"])
    raise SystemExit("core_icount: cargo did not report the bench executable")


def measure(binary: Path, workload: str) -> int:
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=no",
        "--cachegrind-out-file=/dev/null",
        str(binary),
        workload,
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout + proc.stderr)
        raise SystemExit(
            f"core_icount: {workload} exited {proc.returncode} under valgrind"
        )
    match = IREFS_RE.search(proc.stderr)
    if match is None:
        sys.stderr.write(proc.stderr)
        raise SystemExit(f"core_icount: no 'I refs' line for {workload}")
    return int(match.group(1).replace(",", ""))


def workloads(binary: Path) -> list[str]:
    proc = subprocess.run(
        [str(binary), "--list"], capture_output=True, text=True, check=True
    )
    names = [line.strip() for line in proc.stdout.splitlines() if line.strip()]
    if not names:
        raise SystemExit("core_icount: the binary listed no workloads")
    return names


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    if shutil.which("valgrind") is None:
        raise SystemExit(
            "core_icount: valgrind is not on PATH (it ships in the pkgs/id dev shell on Linux)"
        )
    binary = args.binary or build_binary()
    noop = measure(binary, "noop")
    counts = {name: measure(binary, name) - noop for name in workloads(binary)}

    if args.write:
        BASELINE.write_text(
            json.dumps(
                {"format": FORMAT_VERSION, "unit": "instructions", "counts": counts},
                indent=2,
                sort_keys=True,
            )
            + "\n",
            encoding="utf-8",
        )
        print(f"wrote {BASELINE.relative_to(ID_ROOT)}: {len(counts)} workloads")
        for name, count in counts.items():
            print(f"  {name}: {count}")
        return 0

    baseline = json.loads(BASELINE.read_text(encoding="utf-8"))
    if baseline.get("format") != FORMAT_VERSION:
        raise SystemExit(
            f"core_icount: baseline format {baseline.get('format')!r}, expected {FORMAT_VERSION}"
        )
    expected = baseline["counts"]
    report = []
    failed = False
    for name in sorted(set(expected) | set(counts)):
        base = expected.get(name)
        now = counts.get(name)
        if base is None or now is None:
            status = "missing-baseline" if base is None else "missing-workload"
            failed = True
            report.append(
                {
                    "workload": name,
                    "baseline": base,
                    "current": now,
                    "delta_percent": None,
                    "status": status,
                }
            )
            continue
        delta = (now - base) * 100.0 / base if base else 0.0
        status = "regressed" if delta > args.threshold else "ok"
        failed |= status == "regressed"
        report.append(
            {
                "workload": name,
                "baseline": base,
                "current": now,
                "delta_percent": round(delta, 3),
                "status": status,
            }
        )

    if args.json:
        print(
            json.dumps(
                {"threshold_percent": args.threshold, "workloads": report}, indent=2
            )
        )
    else:
        for row in report:
            delta = (
                "n/a"
                if row["delta_percent"] is None
                else f"{row['delta_percent']:+.3f}%"
            )
            print(
                f"{row['workload']:<24} baseline={row['baseline']} current={row['current']} delta={delta} {row['status']}"
            )
    if failed:
        print(
            f"core_icount: regression beyond {args.threshold}% or a workload mismatch. If the change is deliberate, "
            "rerun with --write and say why in the commit message.",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
