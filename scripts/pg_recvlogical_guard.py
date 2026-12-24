#!/usr/bin/env python3
"""pg_recvlogical CDC durability guardrail (#27125).

pg_recvlogical advances the server-side replication slot as it writes
decoded changes. With --fsync-interval=0 it never fsyncs the output
file, so a crash can lose changes the slot has already confirmed --
silent CDC data loss. This lint flags that (and related durability
footguns) in wrapper argv lists and runbook text.
"""

import re
import shlex
import sys

# Default pg_recvlogical fsync interval is 10s; anything above this in an
# automated consumer widens the loss window beyond a sane bound.
MAX_FSYNC_INTERVAL = 60


def _option_value(argv, name):
    """Return value for --name=value or --name value, else None."""
    for i, arg in enumerate(argv):
        if arg == name and i + 1 < len(argv):
            return argv[i + 1]
        if arg.startswith(name + "="):
            return arg[len(name) + 1 :]
    return None


def lint_argv(argv):
    """Return a list of findings for one pg_recvlogical invocation."""
    findings = []
    if not argv or "pg_recvlogical" not in argv[0]:
        return ["not a pg_recvlogical invocation"]
    raw = _option_value(argv, "--fsync-interval")
    if raw is None:
        findings.append(
            "no explicit --fsync-interval: automated wrappers must pin the "
            "durability bound instead of inheriting the default"
        )
    else:
        try:
            interval = int(raw)
        except ValueError:
            findings.append(f"--fsync-interval={raw!r} is not an integer")
            interval = None
        if interval is not None:
            if interval == 0:
                findings.append(
                    "--fsync-interval=0 disables fsync: the slot LSN can "
                    "advance past changes that are not durable on disk"
                )
            elif interval < 0:
                findings.append("--fsync-interval must not be negative")
            elif interval > MAX_FSYNC_INTERVAL:
                findings.append(
                    f"--fsync-interval={interval} exceeds {MAX_FSYNC_INTERVAL}s: "
                    "loss window too wide for an automated CDC consumer"
                )
    if _option_value(argv, "--slot") is None and "-S" not in argv:
        findings.append("no --slot: unnamed slots cannot be monitored for lag")
    outfile = _option_value(argv, "--file") or _option_value(argv, "-f")
    if outfile == "-":
        findings.append(
            "--file=- streams to stdout: fsync durability does not apply; "
            "the downstream consumer owns durability and must say so"
        )
    if "--no-loop" in argv and "--create-slot" in argv:
        findings.append(
            "--create-slot with --no-loop creates a slot that is never "
            "consumed; it will retain WAL until dropped"
        )
    return findings


def lint_runbook(text):
    """Scan runbook/wrapper text for pg_recvlogical invocations."""
    findings = []
    for lineno, line in enumerate(text.splitlines(), 1):
        if "pg_recvlogical" not in line:
            continue
        stripped = line.strip()
        if stripped.startswith("#"):
            continue
        try:
            argv = shlex.split(stripped)
        except ValueError:
            findings.append(f"line {lineno}: unparseable shell line")
            continue
        # Drop leading env assignments / sudo-style prefixes.
        while argv and ("=" in argv[0] and not argv[0].startswith("-")):
            argv = argv[1:]
        if not argv or "pg_recvlogical" not in argv[0]:
            continue
        for finding in lint_argv(argv):
            findings.append(f"line {lineno}: {finding}")
    return findings


def main():
    good = [
        "pg_recvlogical",
        "-d",
        "app",
        "--slot=cdc",
        "--start",
        "--fsync-interval=10",
        "-f",
        "/var/lib/cdc/out.json",
    ]
    assert lint_argv(good) == [], lint_argv(good)
    bad = [
        "pg_recvlogical",
        "-d",
        "app",
        "--slot=cdc",
        "--start",
        "--fsync-interval=0",
        "-f",
        "/var/lib/cdc/out.json",
    ]
    assert any("fsync-interval=0" in f for f in lint_argv(bad))
    print("pg_recvlogical_guard: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
