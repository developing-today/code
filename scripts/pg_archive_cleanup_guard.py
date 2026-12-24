#!/usr/bin/env python3
"""PostgreSQL WAL archive-cleanup extension guard (#27134).

``pg_archivecleanup`` only prunes archived WAL files whose names it
recognizes.  When ``archive_command`` compresses segments
(``... %p.gz``), the standby's ``archive_cleanup_command`` must pass
``-x .gz`` (``--strip-extension``) with exactly that suffix, or the
archive grows forever while cleanup reports success.  The mirror
mistake -- stripping an extension the archive never adds -- makes
cleanup look for names that do not exist.  This guard cross-checks
the two commands, the ``%p``/``%f``/``%r`` placeholders, that both
point at the same archive directory, and that a ``--dry-run``
(``-n``) pass is recorded before automated pruning is enabled.
"""

from __future__ import annotations

import re
import shlex

KNOWN_SUFFIXES = (".gz", ".zst", ".lz4", ".bz2", ".xz", ".lzo", ".br", ".snappy")


def archive_suffix(archive_command):
    """Compression suffix archive_command appends, or None."""
    if not archive_command:
        return None
    for suffix in KNOWN_SUFFIXES:
        # %f.gz, %p.gz, or a redirect/target ending in the suffix
        if re.search(r"%[pf]" + re.escape(suffix) + r"\b", archive_command):
            return suffix
        if re.search(
            r"[\w./-]+" + re.escape(suffix) + r"(\s|$|')", archive_command
        ) and re.search(r"\b(gzip|zstd|lz4|bzip2|xz|brotli)\b", archive_command):
            return suffix
    return None


def cleanup_extension(cleanup_command):
    """The -x/--strip-extension value, or None."""
    if not cleanup_command:
        return None
    try:
        argv = shlex.split(cleanup_command)
    except ValueError:
        argv = cleanup_command.split()
    for i, a in enumerate(argv):
        if a in ("-x", "--strip-extension") and i + 1 < len(argv):
            return argv[i + 1]
        if a.startswith("--strip-extension="):
            return a.split("=", 1)[1]
        if re.fullmatch(r"-x\..+", a):
            return a[2:]
    return None


def _archive_dir(command):
    """First absolute path argument that looks like an archive dir."""
    if not command:
        return None
    for token in shlex.split(command):
        token = token.strip("'\"")
        if token.startswith("/") and "%" not in token:
            # strip a trailing filename-ish component
            if re.search(r"\.(gz|zst|lz4|bz2|xz)$", token):
                token = token.rsplit("/", 1)[0]
            return token.rstrip("/")
    return None


def check_pair(archive_command, cleanup_command):
    """Cross-check archive_command vs archive_cleanup_command."""
    f = []
    if archive_command:
        if "%p" not in archive_command:
            f.append(
                (
                    "error",
                    "archive_command never references %p (the WAL "
                    "file path); it cannot archive the segment",
                )
            )
        if "%f" not in archive_command:
            f.append(
                (
                    "warning",
                    "archive_command never references %f (the WAL "
                    "file name); the archived name is probably "
                    "wrong",
                )
            )
    if cleanup_command:
        if "pg_archivecleanup" in cleanup_command and "%r" not in cleanup_command:
            f.append(
                (
                    "error",
                    "archive_cleanup_command never references %r "
                    "(the restartpoint file); cleanup cannot know "
                    "what is safe to prune",
                )
            )
    suffix = archive_suffix(archive_command)
    ext = cleanup_extension(cleanup_command)
    if suffix and not ext:
        f.append(
            (
                "error",
                f"archive_command compresses to {suffix} but "
                "archive_cleanup_command passes no -x; "
                "pg_archivecleanup will never match the archived "
                "names and the archive grows without bound",
            )
        )
    elif ext and not suffix:
        f.append(
            (
                "error",
                f"archive_cleanup_command strips {ext} but "
                "archive_command adds no compression suffix; "
                "cleanup looks for names that do not exist",
            )
        )
    elif suffix and ext and suffix != ext:
        f.append(
            (
                "error",
                f"extension mismatch: archive_command produces "
                f"{suffix} but cleanup strips {ext}",
            )
        )
    if ext and not ext.startswith("."):
        f.append(
            ("error", f"-x value {ext!r} must include the leading dot (e.g. -x .gz)")
        )
    adir, cdir = _archive_dir(archive_command), _archive_dir(cleanup_command)
    if (
        adir
        and cdir
        and adir != cdir
        and not cdir.startswith(adir + "/")
        and not adir.startswith(cdir + "/")
    ):
        f.append(
            (
                "warning",
                f"archive dir {adir} and cleanup dir {cdir} "
                "differ; confirm cleanup prunes the archive the "
                "primary actually writes",
            )
        )
    return f


def check_runbook(text):
    """A pruning runbook must show a dry-run before enabling cleanup."""
    f = []
    enables = re.search(r"archive_cleanup_command\s*=", text)
    dry = re.search(r"pg_archivecleanup[^'\n]*\s(-n|--dry-run)\b", text)
    if enables and not dry:
        f.append(
            (
                "error",
                "runbook enables archive_cleanup_command with no "
                "recorded pg_archivecleanup --dry-run (-n) pass; "
                "verify what would be pruned before automated "
                "pruning deletes WAL",
            )
        )
    m_archive = re.search(r"archive_command\s*=\s*'([^']*)'", text)
    m_cleanup = re.search(r"archive_cleanup_command\s*=\s*'([^']*)'", text)
    if m_archive or m_cleanup:
        f.extend(
            check_pair(
                m_archive.group(1) if m_archive else None,
                m_cleanup.group(1) if m_cleanup else None,
            )
        )
    return f


def _self_check():
    archive = "gzip -c %p > /wal_archive/%f.gz"
    cleanup = "pg_archivecleanup -x .gz /wal_archive %r"
    assert archive_suffix(archive) == ".gz"
    assert cleanup_extension(cleanup) == ".gz"
    assert check_pair(archive, cleanup) == [], check_pair(archive, cleanup)
    assert check_pair(archive, "pg_archivecleanup /wal_archive %r")
    assert check_pair("cp %p /wal_archive/%f", cleanup)
    book = (
        "archive_command = 'gzip -c %p > /wal_archive/%f.gz'\n"
        "archive_cleanup_command = "
        "'pg_archivecleanup -x .gz /wal_archive %r'\n"
        "# verified: pg_archivecleanup -n -x .gz /wal_archive "
        "0000000100000000000000A1\n"
    )
    assert check_runbook(book) == [], check_runbook(book)
    print("pg_archive_cleanup_guard self-check ok")


if __name__ == "__main__":
    _self_check()
