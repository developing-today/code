#!/usr/bin/env python3
"""Opt-in read-only jobs observation; NOT full CLI parity or a cutover gate.

Argument contract (#3352): strict argparse without abbreviation; validate all
arguments and pure constraints before filesystem access or subprocesses.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def stamp():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def parse(argv):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("fleet", "legacy", "output-dir"):
        p.add_argument("--" + name, required=True)
    p.add_argument("--timeout", type=int, default=60)
    a = p.parse_args(argv)
    for name in ("fleet", "legacy", "output_dir"):
        if not Path(getattr(a, name)).is_absolute():
            p.error("--" + name.replace("_", "-") + " must be absolute")
    if not 1 <= a.timeout <= 300:
        p.error("--timeout must be 1..300 seconds")
    return a


def command(argv, directory, label, timeout):
    record = {"argv": argv, "started": stamp(), "status": None}
    for stream in ("stdout", "stderr"):
        record[stream] = str(directory / (label + "." + stream))
    with (
        Path(record["stdout"]).open("wb") as out,
        Path(record["stderr"]).open("wb") as err,
    ):
        try:
            record["status"] = subprocess.run(
                argv,
                stdout=out,
                stderr=err,
                timeout=timeout,
                stdin=subprocess.DEVNULL,
                check=False,
            ).returncode
        except (subprocess.TimeoutExpired, OSError) as exc:
            record["error"] = str(exc)
    record["finished"] = stamp()
    return record


def jobs_json(record):
    # Oracle: valid jobs object, compared structurally without formatting/order
    # of object keys. Lists retain order. Reject non-standard JSON constants.
    def invalid(value):
        raise ValueError("non-standard JSON constant: " + value)

    value = json.loads(Path(record["stdout"]).read_bytes(), parse_constant=invalid)
    if not isinstance(value, dict) or not isinstance(value.get("jobs"), list):
        raise ValueError("expected JSON object with jobs array")
    return value


def run(a, runner=command):
    fleet, legacy, directory = Path(a.fleet), Path(a.legacy), Path(a.output_dir)
    frozen = Path(__file__).resolve().parents[1] / "laptop-agent-legacy.py"
    if digest(legacy) != digest(frozen):
        raise ValueError(
            "--legacy must match the checkout's frozen laptop-agent-legacy.py"
        )
    fleet_sha, legacy_sha = digest(fleet), digest(legacy)
    directory.mkdir(mode=0o700)  # Never overwrite an earlier observation.
    report = {
        "scope": "jobs-only; lifecycle/fallback unverified; no cutover claim",
        "caveat": "Non-atomic snapshots: mismatch is not proof of regression, even if legacy brackets match.",
        "started": stamp(),
        "fleet_sha256": fleet_sha,
        "legacy_sha256": legacy_sha,
        "commands": [],
        "snapshot": "unverified",
        "semantic_json": "unverified",
        "byte_parity": "unverified",
        "outcome": "unverified",
    }
    try:
        commands = [
            ("version", [a.fleet, "--version"]),
            ("capabilities", [a.fleet, "capabilities"]),
            ("legacy-before", [sys.executable, "-I", a.legacy, "jobs"]),
            ("candidate", [a.fleet, "laptop-agent", "jobs"]),
            ("legacy-after", [sys.executable, "-I", a.legacy, "jobs"]),
        ]
        for label, argv in commands:
            report["commands"].append(runner(argv, directory, label, a.timeout))
        before, candidate, after = report["commands"][2:]
        records = (before, candidate, after)
        if all(r["status"] is not None for r in records):
            # Byte oracle covers stdout, stderr AND status, independently of JSON.
            for stream in ("stdout", "stderr"):
                report[stream + "_equal"] = (
                    len({Path(r[stream]).read_bytes() for r in records}) == 1
                )
            report["status_equal"] = len({r["status"] for r in records}) == 1
            report["byte_parity"] = (
                "passed"
                if all(
                    report[k] for k in ("stdout_equal", "stderr_equal", "status_equal")
                )
                else "failed"
            )
        if all(r["status"] == 0 for r in records):
            try:
                values = [jobs_json(r) for r in records]
                # Canonical JSON avoids Python's True == 1 equality trap.
                values = [json.dumps(v, sort_keys=True) for v in values]
                report["snapshot"] = (
                    "stable-bracket" if values[0] == values[2] else "unstable"
                )
                report["semantic_json"] = (
                    "passed" if values[0] == values[1] else "failed"
                )
            except (ValueError, UnicodeError) as exc:
                report["semantic_json"] = "failed"
                report["json_error"] = str(exc)
        report["provenance_unchanged"] = (
            digest(fleet) == fleet_sha and digest(legacy) == legacy_sha
        )
        if report["snapshot"] == "unstable" or not report["provenance_unchanged"]:
            report["semantic_json"] = report["byte_parity"] = "unverified"
        metadata_ok = all(r["status"] == 0 for r in report["commands"][:2])
        report["metadata_ok"] = metadata_ok
        if metadata_ok and report["provenance_unchanged"]:
            outcomes = [report["semantic_json"], report["byte_parity"]]
            if outcomes == ["passed", "passed"]:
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
