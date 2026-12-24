#!/usr/bin/env python3
"""Automated reindexdb invocation lint (#27356).

Cluster reindex jobs that run unattended (cron, systemd timers, runbook
automation) must not take long-lived ACCESS EXCLUSIVE locks or open an
unbounded number of connections against the cluster:

* ``--concurrently`` is required for ordinary automated reindexing, so
  reads/writes keep flowing while indexes rebuild.  The one exception
  is ``--system`` (system catalogs), which cannot be reindexed
  concurrently -- such a run is a maintenance-window operation, not a
  routine job, and must not pretend otherwise.
* ``--jobs`` must be explicitly bounded *below* ``max_connections``:
  every job holds its own connection, and a reindex that can consume
  the whole connection budget starves the application it maintains.
  A ``--jobs`` value whose bound cannot be checked (no declared
  ``max_connections``) is a finding, not a pass.
* ``--jobs`` must never be combined with ``--system``.
* ``-W``/``--password`` (interactive password prompt) stalls an
  unattended job forever; automated runs use ``-w``/``--no-password``
  with a credential source that does not prompt.

This module audits argument lists and script text; it never connects
to a database.
"""

from __future__ import annotations

import shlex
import sys

_VALUE_FLAGS = {
    "--jobs": "jobs",
    "-j": "jobs",
    "--dbname": "dbname",
    "-d": "dbname",
    "--table": "table",
    "-t": "table",
    "--index": "index",
    "-i": "index",
    "--schema": "schema",
    "-S": "schema",
    "--host": "host",
    "-h": "host",
    "--port": "port",
    "-p": "port",
    "--username": "username",
    "-U": "username",
    "--maintenance-db": "maintenance_db",
}

_BOOL_FLAGS = {
    "--concurrently": "concurrently",
    "--system": "system",
    "--all": "all",
    "-a": "all",
    "--echo": "echo",
    "-e": "echo",
    "--verbose": "verbose",
    "-v": "verbose",
    "--quiet": "quiet",
    "-q": "quiet",
    "--no-password": "no_password",
    "-w": "no_password",
    "--password": "password_prompt",
    "-W": "password_prompt",
}


def parse_reindexdb_args(args):
    """Parse a reindexdb argument list (or shell string) into options."""
    if isinstance(args, str):
        args = shlex.split(args)
    options = {}
    positional = []
    i = 0
    while i < len(args):
        arg = args[i]
        if arg in _BOOL_FLAGS:
            options[_BOOL_FLAGS[arg]] = True
        elif "=" in arg and arg.split("=", 1)[0] in _VALUE_FLAGS:
            flag, value = arg.split("=", 1)
            options[_VALUE_FLAGS[flag]] = value
        elif arg in _VALUE_FLAGS:
            if i + 1 >= len(args):
                raise ValueError("flag {} requires a value".format(arg))
            options[_VALUE_FLAGS[arg]] = args[i + 1]
            i += 1
        elif arg.startswith("-") and arg != "-":
            options.setdefault("unknown_flags", []).append(arg)
        else:
            positional.append(arg)
        i += 1
    if positional:
        options["positional"] = positional
    return options


def recommended_jobs(max_connections):
    """A conservative --jobs bound for a declared max_connections.

    Always strictly below ``max_connections`` (the lint's hard rule)
    and capped so a reindex stays a background citizen: at most a
    quarter of the connection budget, at most 8 jobs.
    """
    if not isinstance(max_connections, int) or max_connections < 2:
        raise ValueError(
            "max_connections must be an integer >= 2 to bound --jobs "
            "below it"
        )
    return max(1, min(8, max_connections // 4))


def validate_reindexdb_args(args, max_connections=None, automated=True):
    """Return findings for one reindexdb invocation's arguments."""
    try:
        options = parse_reindexdb_args(args)
    except ValueError as exc:
        return [str(exc)]
    findings = []
    system = bool(options.get("system"))
    concurrently = bool(options.get("concurrently"))
    jobs_raw = options.get("jobs")

    if automated and options.get("password_prompt"):
        findings.append(
            "reindexdb -W/--password prompts interactively and stalls "
            "an unattended job; use -w/--no-password with a "
            "non-prompting credential source"
        )
    if system and jobs_raw is not None:
        findings.append(
            "reindexdb --jobs must never be combined with --system; "
            "system-catalog reindexing is serial"
        )
    if system and concurrently:
        findings.append(
            "reindexdb --concurrently cannot reindex system catalogs; "
            "--system runs belong in a maintenance window, not in "
            "routine automation"
        )
    if automated and not system and not concurrently:
        findings.append(
            "automated reindexdb must pass --concurrently so the "
            "rebuild does not hold ACCESS EXCLUSIVE locks against "
            "live traffic"
        )
    if jobs_raw is not None:
        try:
            jobs = int(jobs_raw)
        except (TypeError, ValueError):
            findings.append(
                "reindexdb --jobs={!r} is not an integer".format(jobs_raw)
            )
        else:
            if jobs < 1:
                findings.append(
                    "reindexdb --jobs={} must be at least 1".format(jobs)
                )
            elif max_connections is None:
                findings.append(
                    "reindexdb --jobs={} cannot be verified: declare "
                    "the cluster max_connections so the bound can be "
                    "checked".format(jobs)
                )
            elif not isinstance(max_connections, int) or (
                max_connections < 2
            ):
                findings.append(
                    "declared max_connections={!r} is not an integer "
                    ">= 2".format(max_connections)
                )
            elif jobs >= max_connections:
                findings.append(
                    "reindexdb --jobs={} must be bounded below "
                    "max_connections={}; each job holds a connection "
                    "and the reindex must not be able to consume the "
                    "whole budget (recommended <= {})".format(
                        jobs,
                        max_connections,
                        recommended_jobs(max_connections),
                    )
                )
    for flag in options.get("unknown_flags", []):
        findings.append(
            "unrecognized reindexdb flag {!r}; the lint cannot vouch "
            "for this invocation".format(flag)
        )
    return findings


def audit_script(text, max_connections=None):
    """Audit every reindexdb invocation found in script/runbook text."""
    findings = []
    found = 0
    for line in text.splitlines():
        stripped = line.strip()
        if "reindexdb" not in stripped or stripped.startswith("#"):
            continue
        tail = stripped[stripped.index("reindexdb") :]
        tail = tail.split("&&")[0].split(";")[0].rstrip("\\").strip()
        try:
            tokens = shlex.split(tail)
        except ValueError:
            findings.append("unparseable reindexdb line: {!r}".format(line))
            continue
        if not tokens or not tokens[0].endswith("reindexdb"):
            continue
        found += 1
        findings.extend(
            validate_reindexdb_args(
                tokens[1:], max_connections=max_connections
            )
        )
    if found == 0:
        findings.append(
            "no reindexdb invocation found; the reindex job is not "
            "auditable from this script"
        )
    return findings


def _self_check():
    good = ["--all", "--concurrently", "--jobs=4", "-w"]
    assert validate_reindexdb_args(good, max_connections=100) == []
    assert validate_reindexdb_args(["--all"], max_connections=100)
    assert validate_reindexdb_args(
        ["--system", "--jobs=2"], max_connections=100
    )
    assert validate_reindexdb_args(
        ["--all", "--concurrently", "--jobs=100"], max_connections=100
    )
    assert audit_script(
        "reindexdb --all --concurrently --jobs=4 -w",
        max_connections=100,
    ) == []
    assert recommended_jobs(100) == 8
    assert recommended_jobs(8) == 2
    print("pg_reindexdb_lint self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
