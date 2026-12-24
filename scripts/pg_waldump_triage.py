#!/usr/bin/env python3
"""Deterministic pg_waldump invocation builder for WAL triage (#27144).

Builds the exact argv for relation/block/fork-filtered WAL inspection
(PostgreSQL docs, pg_waldump: -R/--relation, -B/--block, -F/--fork,
-q/--quiet, -z/--stats) plus --save-fullpage diagnostics, whose
full-page images are collected as a tar archive under TMPDIR.
Invalid combinations are rejected before a runbook command is handed
to an operator, and flag order is fixed so invocations diff cleanly.
"""
from dataclasses import dataclass

FORKS = ("main", "fsm", "vm", "init")
STATS_MODES = ("record", "relation")


@dataclass(frozen=True)
class WaldumpRequest:
    wal_path: str
    relation: int | None = None      # relfilenode, -R
    block: int | None = None         # block number, -B
    fork: str | None = None          # -F
    wait: bool = False               # -w: wait for WAL to become available
    stats: str | None = None         # -z mode
    save_fullpage: bool = False      # --save-fullpage
    quiet: bool = False              # -q
    tmpdir: str | None = None        # TMPDIR for the fullpage tar archive


def validate(req: WaldumpRequest) -> list[str]:
    violations = []
    if not req.wal_path:
        violations.append("wal_path is required")
    if req.relation is not None and req.relation <= 0:
        violations.append("relation (relfilenode) must be positive")
    if req.block is not None:
        if req.block < 0:
            violations.append("block cannot be negative")
        if req.relation is None:
            violations.append(
                "-B block filtering requires -R relation; a bare block "
                "number matches every relation in the segment")
    if req.fork is not None:
        if req.fork not in FORKS:
            violations.append(f"fork must be one of {FORKS}")
        if req.relation is None:
            violations.append("-F fork filtering requires -R relation")
    if req.stats is not None and req.stats not in STATS_MODES:
        violations.append(f"stats mode must be one of {STATS_MODES}")
    if req.quiet and req.stats is not None:
        violations.append(
            "-q suppresses the record output that -z statistics "
            "summarize; pick one")
    if req.save_fullpage:
        if not req.tmpdir:
            violations.append(
                "--save-fullpage writes a tar archive under TMPDIR; "
                "set tmpdir explicitly so the archive is findable")
        elif not req.tmpdir.startswith("/"):
            violations.append("tmpdir must be an absolute path")
    return violations


def fullpage_tar_path(req: WaldumpRequest) -> str:
    """Deterministic archive path for --save-fullpage output."""
    if not req.save_fullpage or not req.tmpdir:
        raise ValueError("fullpage tar path requires save_fullpage + tmpdir")
    base = req.wal_path.rstrip("/").rsplit("/", 1)[-1]
    return f"{req.tmpdir.rstrip('/')}/pg_waldump-fullpage-{base}.tar"


def build_argv(req: WaldumpRequest) -> list[str]:
    """Fixed-order argv; raises ValueError listing every violation."""
    violations = validate(req)
    if violations:
        raise ValueError("; ".join(violations))
    argv = ["pg_waldump"]
    if req.relation is not None:
        argv += ["-R", str(req.relation)]
    if req.block is not None:
        argv += ["-B", str(req.block)]
    if req.fork is not None:
        argv += ["-F", req.fork]
    if req.wait:
        argv.append("-w")
    if req.stats is not None:
        argv += ["-z", req.stats]
    if req.save_fullpage:
        argv.append("--save-fullpage")
    if req.quiet:
        argv.append("-q")
    argv.append(req.wal_path)
    return argv
