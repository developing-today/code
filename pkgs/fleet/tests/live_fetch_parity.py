#!/usr/bin/env python3
"""Opt-in read-only remote fetch evidence, NOT full CLI parity or retirement.

Argument contract (#3352): strict argparse, no abbreviation; all arguments and
pure value constraints are checked before filesystem access or subprocesses.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys


def stamp():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def parse(argv):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for option in ("fleet", "legacy", "remote-file", "expected-sha256", "output-dir"):
        p.add_argument("--" + option, required=True)
    p.add_argument("--fixture-size", type=int, required=True)
    p.add_argument("--chunk", type=int, default=4096)
    p.add_argument("--timeout", type=int, default=60)
    a = p.parse_args(argv)
    for name in ("fleet", "legacy", "remote_file", "output_dir"):
        if not Path(getattr(a, name)).is_absolute():
            p.error("--" + name.replace("_", "-") + " must be absolute")
    if not re.fullmatch(r"[0-9a-fA-F]{64}", a.expected_sha256):
        p.error("--expected-sha256 must be 64 hex digits")
    if not 1 <= a.chunk <= 1048576:
        p.error("--chunk must be 1..1048576")
    if not a.chunk < a.fixture_size <= 64 * 1048576:
        p.error("--fixture-size must exceed --chunk and be <=64 MiB")
    if not 1 <= a.timeout <= 300:
        p.error("--timeout must be 1..300 seconds")
    a.expected_sha256 = a.expected_sha256.lower()
    return a


def command(argv, directory, label, timeout):
    record = {"argv": argv, "started": stamp(), "status": None}
    with (
        (directory / (label + ".stdout")).open("wb") as out,
        (directory / (label + ".stderr")).open("wb") as err,
    ):
        try:
            record["status"] = subprocess.run(
                argv,
                stdout=out,
                stderr=err,
                timeout=timeout,
                check=False,
                stdin=subprocess.DEVNULL,
            ).returncode
        except (subprocess.TimeoutExpired, OSError) as exc:
            record["error"] = str(exc)
    record["finished"] = stamp()
    record["stdout"] = str(directory / (label + ".stdout"))
    record["stderr"] = str(directory / (label + ".stderr"))
    return record


def evaluate(case, record, out, seed, a):
    """Oracle: trusted fixture SHA/size; exact overshoot refusal + unchanged bytes."""
    if record["status"] is None:
        return "unverified"
    if case == "overshoot":
        refusal = (
            f"local {out} is {len(seed)} bytes but remote {a.remote_file} "
            f"is only {a.fixture_size}; refusing to append — remove or "
            "rename the local file and retry"
        )
        stderr = Path(record["stderr"]).read_text(errors="replace")
        if record["status"] == 0:
            return "failed"
        if not stderr.strip().endswith(refusal):
            return "unverified"  # transport failure is not a refusal observation
        return "passed" if out.is_file() and out.read_bytes() == seed else "failed"
    if record["status"] != 0:
        return "unverified"
    if not out.is_file() or out.stat().st_size != a.fixture_size:
        return "failed"
    receipt = (
        rf"fetched {a.fixture_size} bytes from {re.escape(a.remote_file)} -> "
        rf"{re.escape(str(out))} in [1-9][0-9]* round trip\(s\)"
        + (rf" \(resumed from offset {len(seed)}\)" if seed else "")
        + r"\n?"
    )
    streams_ok = (
        Path(record["stdout"]).read_bytes() == b""
        and re.fullmatch(receipt, Path(record["stderr"]).read_text()) is not None
    )
    return "passed" if streams_ok and digest(out) == a.expected_sha256 else "failed"


def run(a, runner=command):
    directory = Path(a.output_dir)
    # Refuse selectors, wrappers and unknown oracles: execute only a byte-identical
    # copy of this checkout's independent frozen implementation, via Python -I.
    legacy = Path(a.legacy)
    frozen = Path(__file__).resolve().parents[1] / "laptop-agent-legacy.py"
    if digest(legacy) != digest(frozen):
        raise ValueError(
            "--legacy must match the checkout's frozen laptop-agent-legacy.py"
        )
    fleet = Path(a.fleet)
    if not fleet.is_file():
        raise ValueError("--fleet must name an existing candidate binary")
    directory.mkdir(mode=0o700)  # exclusive: even an empty existing dir is refused
    report = {
        "scope": "fetch-only; no retirement claim",
        "started": stamp(),
        "fixture": {
            "path": a.remote_file,
            "size": a.fixture_size,
            "sha256": a.expected_sha256,
            "chunk": a.chunk,
        },
        "fleet_sha256": digest(fleet),
        "legacy_sha256": digest(legacy),
        "commands": [],
        "cases": [],
        "outcome": "unverified",
    }
    try:
        for label, args in (
            ("version", [a.fleet, "--version"]),
            ("capabilities", [a.fleet, "capabilities"]),
        ):
            record = runner(args, directory, label, a.timeout)
            report["commands"].append(record)
            if record["status"] == 0:
                report[label] = Path(record["stdout"]).read_text(errors="replace")
        seed = None
        for case in ("fresh", "resume", "complete", "overshoot"):
            for name, prefix in (
                ("legacy", [sys.executable, "-I", a.legacy]),
                ("candidate", [a.fleet, "laptop-agent"]),
            ):
                label = name + "-" + case
                out = directory / (label + ".bin")
                initial = b""
                if case != "fresh":
                    if seed is None:
                        report["cases"].append({"case": label, "outcome": "unverified"})
                        continue
                    initial = {
                        "resume": seed[: len(seed) // 2],
                        "complete": seed,
                        "overshoot": seed + b"!",
                    }[case]
                    out.write_bytes(initial)
                record = runner(
                    prefix
                    + ["fetch", "--chunk", str(a.chunk), a.remote_file, str(out)],
                    directory,
                    label,
                    a.timeout,
                )
                report["commands"].append(record)
                result = evaluate(case, record, out, initial, a)
                report["cases"].append(
                    {
                        "case": label,
                        "outcome": result,
                        "sha256": digest(out) if out.is_file() else None,
                    }
                )
                if case == "fresh" and name == "legacy" and result == "passed":
                    seed = out.read_bytes()
        outcomes = [item["outcome"] for item in report["cases"]]
        metadata_ok = all(c["status"] == 0 for c in report["commands"][:2])
        unchanged = (
            digest(fleet) == report["fleet_sha256"]
            and digest(legacy) == report["legacy_sha256"]
        )
        if outcomes == ["passed"] * 8 and metadata_ok and unchanged:
            report["outcome"] = "passed"
        elif "failed" in outcomes:
            report["outcome"] = "failed"
    except (OSError, ValueError) as exc:
        report["error"] = str(exc)
    finally:
        report["finished"] = stamp()
        (directory / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def main(argv=None):
    a = parse(argv)
    try:
        report = run(a)
    except (OSError, ValueError) as exc:
        print(f"unverified: {exc}", file=sys.stderr)
        return 2
    print(
        json.dumps(
            {
                "outcome": report["outcome"],
                "report": str(Path(a.output_dir) / "report.json"),
            }
        )
    )
    return {"passed": 0, "failed": 1, "unverified": 2}[report["outcome"]]


if __name__ == "__main__":
    sys.exit(main())
