#!/usr/bin/env python3
"""PostgreSQL pg_restore disaster-recovery guard (#27278).

Standardizes restore runbooks around the flags that bite during an
incident: ``--exit-on-error`` must be on (a restore that plows past
errors leaves a half-restored database that looks successful), ``-j``
parallel jobs and ``--single-transaction`` are mutually exclusive,
``-j`` needs a seekable archive format (custom/directory/tar, never
plain), ``--section`` values are only pre-data/data/post-data, TOC
listing (``-l``) is not a restore, selective restore needs ``-L``,
and a runbook is not done until post-restore ANALYZE runs (freshly
restored tables have no planner statistics).
"""

from __future__ import annotations

import re
import shlex

SECTIONS = ("pre-data", "data", "post-data")
FORMATS = {
    "c": "custom",
    "custom": "custom",
    "d": "directory",
    "directory": "directory",
    "t": "tar",
    "tar": "tar",
    "p": "plain",
    "plain": "plain",
}


def _parse(argv):
    """Normalize a pg_restore argv (list or shell string) to options."""
    if isinstance(argv, str):
        argv = shlex.split(argv)
    opts = {
        "jobs": None,
        "single_transaction": False,
        "exit_on_error": False,
        "sections": [],
        "format": None,
        "list": False,
        "use_list": None,
        "dbname": None,
        "clean": False,
        "create": False,
        "positional": [],
    }
    i = 0
    while i < len(argv):
        a = argv[i]

        def val(inline=None):
            nonlocal i
            if inline is not None:
                return inline
            i += 1
            return argv[i] if i < len(argv) else None

        if a in ("-j", "--jobs"):
            opts["jobs"] = val()
        elif a.startswith("--jobs="):
            opts["jobs"] = a.split("=", 1)[1]
        elif re.fullmatch(r"-j\d+", a):
            opts["jobs"] = a[2:]
        elif a in ("-1", "--single-transaction"):
            opts["single_transaction"] = True
        elif a == "--exit-on-error":
            opts["exit_on_error"] = True
        elif a == "--section":
            opts["sections"].append(val())
        elif a.startswith("--section="):
            opts["sections"].append(a.split("=", 1)[1])
        elif a in ("-F", "--format"):
            opts["format"] = val()
        elif a.startswith("--format="):
            opts["format"] = a.split("=", 1)[1]
        elif a in ("-l", "--list"):
            opts["list"] = True
        elif a in ("-L", "--use-list"):
            opts["use_list"] = val()
        elif a.startswith("--use-list="):
            opts["use_list"] = a.split("=", 1)[1]
        elif a in ("-d", "--dbname"):
            opts["dbname"] = val()
        elif a.startswith("--dbname="):
            opts["dbname"] = a.split("=", 1)[1]
        elif a in ("-c", "--clean"):
            opts["clean"] = True
        elif a in ("-C", "--create"):
            opts["create"] = True
        elif a == "pg_restore":
            pass
        elif not a.startswith("-"):
            opts["positional"].append(a)
        i += 1
    return opts


def check_command(argv):
    """Return (severity, message) findings for one pg_restore command."""
    o = _parse(argv)
    f = []
    jobs = None
    if o["jobs"] is not None:
        try:
            jobs = int(o["jobs"])
        except (TypeError, ValueError):
            f.append(("error", f"-j value {o['jobs']!r} is not an integer"))
        else:
            if jobs < 1:
                f.append(("error", f"-j {jobs} must be at least 1"))
            elif jobs > 64:
                f.append(
                    (
                        "warning",
                        f"-j {jobs} is far past useful parallelism; "
                        "cap jobs near the host core count",
                    )
                )
    fmt = FORMATS.get(str(o["format"]).lower()) if o["format"] else None
    if o["format"] and fmt is None:
        f.append(
            (
                "error",
                f"unknown --format {o['format']!r}; "
                "expected custom, directory, tar, or plain",
            )
        )
    if jobs and jobs > 1 and o["single_transaction"]:
        f.append(
            (
                "error",
                "-j and --single-transaction are mutually exclusive; "
                "pick parallel jobs or one atomic transaction",
            )
        )
    if jobs and jobs > 1 and fmt == "plain":
        f.append(
            (
                "error",
                "-j needs a seekable archive (custom/directory/tar); "
                "plain-format dumps cannot restore in parallel",
            )
        )
    for s in o["sections"]:
        if s not in SECTIONS:
            f.append(
                (
                    "error",
                    f"--section={s!r} is invalid; expected one of "
                    "pre-data, data, post-data",
                )
            )
    if o["sections"] and "data" in o["sections"] and "pre-data" not in o["sections"]:
        f.append(
            (
                "warning",
                "--section=data without pre-data assumes the schema "
                "already exists; document that precondition",
            )
        )
    if o["list"] and o["dbname"]:
        f.append(
            (
                "error",
                "-l lists the table of contents and restores nothing; "
                "combining it with -d in a runbook step is a no-op "
                "restore",
            )
        )
    if not o["list"] and not o["exit_on_error"]:
        f.append(
            (
                "error",
                "--exit-on-error is required: without it pg_restore "
                "continues past errors and can exit having left a "
                "partially restored database",
            )
        )
    if o["clean"] and o["create"]:
        f.append(
            (
                "warning",
                "--clean is redundant with --create (the database is "
                "dropped and recreated); drop one so the runbook "
                "says what it does",
            )
        )
    return f


def check_runbook(text):
    """Findings for a restore runbook/script body."""
    f = []
    for line in text.splitlines():
        stripped = line.strip()
        if "pg_restore" in stripped and not stripped.startswith("#"):
            f.extend(check_command(stripped))
    if "pg_restore" in text and not re.search(
        r"\b(ANALYZE|vacuumdb\s+[^|;&]*--analyze)\b", text, re.I
    ):
        f.append(
            (
                "error",
                "runbook has no post-restore ANALYZE step; restored "
                "tables have no planner statistics until analyzed",
            )
        )
    if (
        re.search(r"--section[= ]data\b", text)
        and "pg_restore" in text
        and "-l" not in text
        and "--list" not in text
        and "-L" not in text
    ):
        f.append(
            (
                "warning",
                "selective/section restore without a TOC (-l/-L) "
                "step; list the archive contents before restoring "
                "a subset",
            )
        )
    return f


def _self_check():
    good = "pg_restore -j 4 --exit-on-error -F custom -d appdb app.dump"
    assert check_command(good) == [], check_command(good)
    assert check_command("pg_restore -j 4 -1 --exit-on-error x.dump")
    assert check_command("pg_restore -d appdb x.dump")  # no exit-on-error
    assert check_command("pg_restore -l -d appdb x.dump --exit-on-error")
    book = good + "\npsql -c 'ANALYZE;'\n"
    assert check_runbook(book) == [], check_runbook(book)
    assert check_runbook(good + "\n")
    print("pg_restore_guard self-check ok")


if __name__ == "__main__":
    _self_check()
