#!/usr/bin/env python3
"""Deterministic pg_waldump triage invocations (#27144).

Builds and validates the WAL-inspection commands a corruption
triage runbook should print, so every operator runs the same
thing (PostgreSQL pg_waldump(1)):

* ``-R tblspc/db/rel`` relation filter (OID triple, the format
  pg_waldump itself prints), ``-B block`` block filter (requires
  ``-R``), ``-F fork`` one of main/fsm/vm/init;
* ``-w`` only records with full-page images, ``-z[=record]``
  summary statistics instead of records, ``-q`` quiet (no
  per-record output; pairs with ``--save-fullpage``);
* ``--save-fullpage=DIR`` writes each full-page image to DIR as
  ``TIMELINE-LSN.RELTABLESPACE.DATOID.RELNODE.BLKNO_FORK``,
  subject to the same filters.  For triage bundles DIR lives
  under ``$TMPDIR`` and is tarred up from there -- never from a
  path outside it, and archive member names are validated
  against traversal before anything is extracted or shipped.
"""

import re

FORKS = ("main", "fsm", "vm", "init")
_RELATION = re.compile(r"^[0-9]+/[0-9]+/[0-9]+$")
_SEGMENT = re.compile(r"^[0-9A-Fa-f]{24}$")
_SAVED_IMAGE = re.compile(
    r"^[0-9A-F]{8}-[0-9A-F]{8}-[0-9A-F]{8}\.[0-9]+\.[0-9]+\.[0-9]+\."
    r"[0-9]+_(main|fsm|vm|init)$"
)


def build_command(*, path=None, relation=None, block=None, fork=None,
                  fullpage_only=False, stats=None, quiet=False,
                  save_fullpage=None, startseg=None, endseg=None,
                  limit=None):
    """Return the pg_waldump argv list, or raise ValueError."""
    if block is not None and relation is None:
        raise ValueError("-B/--block requires -R/--relation")
    if relation is not None and not _RELATION.match(str(relation)):
        raise ValueError(
            f"relation must be tblspc/db/rel OID triple, got {relation!r}"
        )
    if block is not None and (not isinstance(block, int) or block < 0):
        raise ValueError(f"block must be a non-negative integer, got {block!r}")
    if fork is not None and fork not in FORKS:
        raise ValueError(f"fork must be one of {FORKS}, got {fork!r}")
    if stats not in (None, True, "record"):
        raise ValueError("stats must be None, True, or 'record'")
    if limit is not None and (not isinstance(limit, int) or limit <= 0):
        raise ValueError(f"limit must be a positive integer, got {limit!r}")
    for label, segment in (("startseg", startseg), ("endseg", endseg)):
        if segment is not None and not _SEGMENT.match(str(segment)):
            raise ValueError(f"{label} must be a 24-hex WAL segment name")
    if endseg is not None and startseg is None:
        raise ValueError("endseg requires startseg")

    argv = ["pg_waldump"]
    if path:
        argv.append(f"--path={path}")
    if relation is not None:
        argv += ["-R", str(relation)]
    if block is not None:
        argv += ["-B", str(block)]
    if fork is not None:
        argv += ["-F", fork]
    if fullpage_only:
        argv.append("-w")
    if stats == "record":
        argv.append("--stats=record")
    elif stats:
        argv.append("-z")
    if quiet:
        argv.append("-q")
    if save_fullpage:
        argv.append(f"--save-fullpage={save_fullpage}")
    if limit is not None:
        argv += ["-n", str(limit)]
    if startseg:
        argv.append(str(startseg).upper())
    if endseg:
        argv.append(str(endseg).upper())
    return argv


def saved_image_name(timeline, lsn_hi, lsn_lo, tablespace, database,
                     relnode, block, fork):
    """The --save-fullpage filename for one image (validates fork)."""
    if fork not in FORKS:
        raise ValueError(f"fork must be one of {FORKS}, got {fork!r}")
    return (
        f"{timeline:08X}-{lsn_hi:08X}-{lsn_lo:08X}."
        f"{tablespace}.{database}.{relnode}.{block}_{fork}"
    )


def is_saved_image_name(name):
    return bool(_SAVED_IMAGE.match(str(name)))


def _inside(child, parent):
    child = str(child).rstrip("/")
    parent = str(parent).rstrip("/")
    return child == parent or child.startswith(parent + "/")


def archive_plan(save_dir, tmpdir, archive_name):
    """Validate a TMPDIR tar bundle of saved full-page images.

    Returns the deterministic tar argv.  Refuses save dirs or
    archive names that escape ``tmpdir``.
    """
    if not tmpdir:
        raise ValueError("TMPDIR must be set for triage bundles")
    if ".." in str(save_dir).split("/") or not _inside(save_dir, tmpdir):
        raise ValueError(f"save_dir {save_dir!r} is not under TMPDIR {tmpdir!r}")
    if "/" in str(archive_name) or str(archive_name) in ("", ".", ".."):
        raise ValueError(f"archive_name must be a bare filename, got {archive_name!r}")
    if not str(archive_name).endswith((".tar", ".tar.gz", ".tgz")):
        raise ValueError("archive_name must end in .tar, .tar.gz, or .tgz")
    return [
        "tar", "--sort=name", "-cf",
        f"{str(tmpdir).rstrip('/')}/{archive_name}",
        "-C", str(save_dir), ".",
    ]


def validate_archive_members(members):
    """Errors for tar members that are not saved full-page images."""
    errors = []
    for member in members:
        name = str(member)
        if name in (".", "./"):
            continue
        base = name[2:] if name.startswith("./") else name
        if "/" in base or ".." in base.split("/"):
            errors.append(f"archive member escapes bundle root: {member!r}")
        elif not is_saved_image_name(base):
            errors.append(f"unexpected archive member: {member!r}")
    return errors
