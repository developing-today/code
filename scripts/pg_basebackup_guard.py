#!/usr/bin/env python3
"""PostgreSQL pg_basebackup incremental/compression guard (#27216).

Pins the runbook rules for incremental base backups: ``--incremental``
needs the previous backup's manifest and a ``pg_combinebackup``
reconstruction step (full backup first, then incrementals in order),
``--compress`` placement is explicit (``client-`` vs ``server-``
method, server-side only for tar format), ``-X none`` is only safe
with WAL archiving actually delivering the needed segments, and a
standby taking backups needs ``full_page_writes=on`` and
``wal_level`` at replica or above.  A backup whose manifest checksums
are NONE cannot anchor an incremental chain.
"""

from __future__ import annotations

import re
import shlex

METHODS = ("none", "gzip", "lz4", "zstd")
CHECKSUMS = ("NONE", "CRC32C", "SHA224", "SHA256", "SHA384", "SHA512")


def parse_compress(spec):
    """Parse --compress=[client-|server-]method[:detail].

    Returns (placement, method, detail) or raises ValueError.
    """
    if not spec:
        raise ValueError("empty --compress specification")
    placement = "client"
    rest = spec
    for prefix in ("client-", "server-"):
        if rest.startswith(prefix):
            placement = prefix[:-1]
            rest = rest[len(prefix) :]
            break
    method, _, detail = rest.partition(":")
    method = method.lower()
    if method not in METHODS:
        raise ValueError(
            f"unknown compression method {method!r}; expected one of "
            + ", ".join(METHODS)
        )
    if method == "none" and detail:
        raise ValueError("--compress=none takes no :detail")
    if detail and method in ("gzip", "zstd", "lz4"):
        # detail may carry level=N (and workers=N for zstd)
        for part in detail.split(","):
            key, eq, value = part.partition("=")
            if not eq or key not in ("level", "workers", "long"):
                raise ValueError(
                    f"unrecognized compression detail {part!r}; expected level=N"
                )
            if key == "level":
                try:
                    level = int(value)
                except ValueError:
                    raise ValueError(f"compression level {value!r} is not an integer")
                hi = 9 if method == "gzip" else 22
                if not 1 <= level <= hi:
                    raise ValueError(f"{method} level {level} outside 1..{hi}")
    return placement, method, detail or None


def _parse(argv):
    if isinstance(argv, str):
        argv = shlex.split(argv)
    o = {
        "incremental": None,
        "compress": None,
        "wal_method": None,
        "format": None,
        "target": None,
        "manifest_checksums": None,
        "checkpoint": None,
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

        for key, names in (
            ("incremental", ("--incremental",)),
            ("compress", ("--compress", "-z")),
            ("wal_method", ("--wal-method", "-X")),
            ("format", ("--format", "-F")),
            ("target", ("--pgdata", "-D")),
            ("manifest_checksums", ("--manifest-checksums",)),
            ("checkpoint", ("--checkpoint",)),
        ):
            if a in names:
                o[key] = val()
            elif any(a.startswith(n + "=") for n in names if n.startswith("--")):
                o[key] = a.split("=", 1)[1]
        i += 1
    return o


def check_command(argv, wal_archiving=False):
    """Findings for one pg_basebackup command."""
    o = _parse(argv)
    f = []
    if o["incremental"] is not None and not o["incremental"]:
        f.append(
            (
                "error",
                "--incremental needs the path to the previous backup's backup_manifest",
            )
        )
    if o["compress"]:
        try:
            placement, method, _ = parse_compress(o["compress"])
        except ValueError as exc:
            f.append(("error", str(exc)))
        else:
            fmt = (o["format"] or "tar").lower()
            if placement == "server" and fmt in ("p", "plain"):
                f.append(
                    (
                        "error",
                        "server-side compression requires tar "
                        "format; plain format can only compress on "
                        "the client",
                    )
                )
            if method != "none" and fmt in ("p", "plain") and placement == "client":
                f.append(
                    (
                        "warning",
                        "client compression of a plain-format "
                        "backup compresses file-by-file; tar format "
                        "is the usual pairing",
                    )
                )
    if (o["wal_method"] or "").lower() == "none" and not wal_archiving:
        f.append(
            (
                "error",
                "-X none without WAL archiving leaves the backup "
                "without the WAL needed to reach consistency",
            )
        )
    if o["manifest_checksums"] is not None:
        algo = o["manifest_checksums"].upper()
        if algo not in CHECKSUMS:
            f.append(
                (
                    "error",
                    f"--manifest-checksums={algo!r} is not one of "
                    + ", ".join(CHECKSUMS),
                )
            )
        elif algo == "NONE" and o["incremental"]:
            f.append(
                (
                    "error",
                    "an incremental backup anchored on a manifest "
                    "with NONE checksums cannot verify the chain",
                )
            )
    if (o["checkpoint"] or "").lower() == "fast":
        f.append(
            (
                "warning",
                "--checkpoint=fast forces an immediate checkpoint; "
                "expect an I/O spike on the source",
            )
        )
    if not o["target"]:
        f.append(
            (
                "warning",
                "no -D target named; the runbook must say where the backup lands",
            )
        )
    return f


def check_chain(backups):
    """Validate an incremental chain: [(kind, manifest), ...] in order.

    kind is 'full' or 'incremental'.  pg_combinebackup reconstructs
    from the full backup followed by each incremental in the order
    taken; a chain starting with an incremental, or with a second
    full backup in the middle, does not reconstruct.
    """
    f = []
    if not backups:
        return [("error", "empty backup chain")]
    if backups[0][0] != "full":
        f.append(
            (
                "error",
                "chain must start with a full backup; "
                "pg_combinebackup cannot reconstruct from an "
                "incremental alone",
            )
        )
    for idx, (kind, manifest) in enumerate(backups):
        if kind not in ("full", "incremental"):
            f.append(("error", f"unknown backup kind {kind!r}"))
        if idx > 0 and kind == "full":
            f.append(
                (
                    "error",
                    "second full backup mid-chain; start a new "
                    "chain instead of appending to this one",
                )
            )
        if kind == "incremental" and not manifest:
            f.append(
                ("error", "incremental backup without a manifest cannot be combined")
            )
    return f


def check_standby_prereqs(settings):
    """Standby backup prerequisites from a settings dict."""
    f = []
    if str(settings.get("full_page_writes", "")).lower() not in ("on", "true", "1"):
        f.append(
            (
                "error",
                "standby backups require full_page_writes=on on "
                "the primary, or torn pages go undetected",
            )
        )
    if str(settings.get("wal_level", "")).lower() in ("", "minimal"):
        f.append(
            (
                "error",
                "wal_level must be replica or logical for base backups from a standby",
            )
        )
    return f


def check_runbook(text):
    f = []
    for line in text.splitlines():
        s = line.strip()
        if "pg_basebackup" in s and not s.startswith("#"):
            f.extend(check_command(s, wal_archiving="archive_mode" in text))
    if "--incremental" in text and "pg_combinebackup" not in text:
        f.append(
            (
                "error",
                "runbook takes incremental backups but never "
                "reconstructs with pg_combinebackup; an untested "
                "chain is not a backup",
            )
        )
    return f


def _self_check():
    assert parse_compress("server-zstd:level=3") == ("server", "zstd", "level=3")
    good = (
        "pg_basebackup -D /backup/full -F tar --compress=server-zstd:level=3 -X stream"
    )
    assert check_command(good) == [], check_command(good)
    assert check_command("pg_basebackup -D /b -F plain --compress=server-gzip")
    assert check_command("pg_basebackup -D /b -X none")
    assert check_chain([("full", "m0"), ("incremental", "m1")]) == []
    assert check_chain([("incremental", "m1")])
    assert (
        check_standby_prereqs({"full_page_writes": "on", "wal_level": "replica"}) == []
    )
    print("pg_basebackup_guard self-check ok")


if __name__ == "__main__":
    _self_check()
