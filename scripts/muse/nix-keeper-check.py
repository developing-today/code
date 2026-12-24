#!/usr/bin/env python3
"""Nix seat assertions (#12752). Usage: nix-keeper-check.py [--help].
No positional arguments or other options; argparse validates before any I/O.
Failures are loud FAILED tokens but exit 0 so the bootstrap can continue.
ACL repair is additive, double-confirmed and fail-closed on ambiguous input.
Store-collapse detection NEVER restores, prunes or writes the store database.
"""

import argparse
import errno
import grp
import os
from pathlib import Path
import pwd
import sqlite3
import stat
import struct
import shutil
import subprocess
import sys
import tempfile

UNDEFINED = 0xFFFFFFFF
ACL = "system.posix_acl_access"


def encode(entries):
    return struct.pack("<I", 2) + b"".join(struct.pack("<HHI", *e) for e in entries)


def decode(blob):
    if len(blob) < 4 or (len(blob) - 4) % 8 or struct.unpack_from("<I", blob)[0] != 2:
        raise ValueError("malformed ACL")
    entries = list(struct.iter_unpack("<HHI", blob[4:]))
    keys = [(tag, ident) for tag, _, ident in entries]
    if keys != sorted(keys):
        raise ValueError("noncanonical ACL ordering")
    if len(keys) != len(set(keys)):
        raise ValueError("duplicate ACL entry")
    for tag, perm, ident in entries:
        if tag not in (1, 2, 4, 8, 16, 32) or not 0 <= perm <= 7:
            raise ValueError("invalid ACL entry")
        if (tag in (2, 8) and ident == UNDEFINED) or (
            tag not in (2, 8) and ident != UNDEFINED
        ):
            raise ValueError("invalid ACL id")
    for tag in (1, 4, 32):
        if sum(e[0] == tag for e in entries) != 1:
            raise ValueError("incomplete base ACL")
    if any(e[0] in (2, 8) for e in entries) and not any(e[0] == 16 for e in entries):
        raise ValueError("named ACL without mask")
    return entries


def add_group(blob, mode, gid, perm):
    entries = (
        decode(blob)
        if blob is not None
        else [
            (1, (mode >> 6) & 7, UNDEFINED),
            (4, (mode >> 3) & 7, UNDEFINED),
            (32, mode & 7, UNDEFINED),
        ]
    )
    existing = [e for e in entries if e[0] == 8 and e[2] == gid]
    if existing:
        mask = next(e[1] for e in entries if e[0] == 16)
        if existing[0][1] != perm or mask & perm != perm:
            raise ValueError("existing nixbld entry or mask disagrees; refusing repair")
        return blob
    old_mask = next(
        (e[1] for e in entries if e[0] == 16), next(e[1] for e in entries if e[0] == 4)
    )
    # Never reactivate masked rights of an existing principal. Keeping all
    # tuples verbatim and granting nixbld may be incompatible: refuse then.
    added_bits = perm & ~old_mask
    if any(value & added_bits for tag, value, _ in entries if tag in (2, 4, 8)):
        raise ValueError("mask widening would grant existing principal new rights")
    entries = [e for e in entries if e[0] != 16]
    entries.extend([(8, perm, gid), (16, old_mask | perm, UNDEFINED)])
    entries.sort(key=lambda e: (e[0], e[2]))
    return encode(entries)


def read_acl(path):
    try:
        return os.getxattr(path, ACL, follow_symlinks=False)
    except OSError as exc:
        if exc.errno == errno.ENODATA:
            return None
        raise


def probe(path, user, perm, gid=993):
    # A child reports 0=allowed, 1=denied. Anything else is an inconclusive
    # probe, NOT permission to write. setpriv avoids Python preexec_fn races.
    if not shutil.which("setpriv"):
        raise RuntimeError("setpriv unavailable")
    result = subprocess.run(
        [
            "setpriv",
            "--reuid",
            str(user.pw_uid),
            "--regid",
            str(user.pw_gid),
            "--groups",
            str(gid),
            sys.executable,
            "-I",
            "-c",
            "import os,sys; sys.exit(0 if os.access(sys.argv[1], int(sys.argv[2]), effective_ids=True) else 1)",
            str(path),
            str(os.X_OK if perm == 1 else os.R_OK),
        ],
        timeout=5,
        capture_output=True,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise RuntimeError("inconclusive nixbld probe")
    return result.returncode == 0


def check_acl(path, gid, perm, user):
    info = path.lstat()
    if not (stat.S_ISDIR(info.st_mode) if perm == 1 else stat.S_ISREG(info.st_mode)):
        raise ValueError("unexpected path type")
    blob = read_acl(path)
    # Parse before probing: malformed/wrong existing entries must stay loud.
    repaired = add_group(blob, info.st_mode, gid, perm)
    allowed = probe(path, user, perm, gid)
    if allowed:
        return None
    if blob == repaired:
        raise ValueError("ACL present but functional probe denied")
    os.setxattr(path, ACL, repaired, follow_symlinks=False)
    if read_acl(path) != repaired or not probe(path, user, perm, gid):
        raise RuntimeError("ACL repair verification failed")
    return f"nix-acl-repaired({path})"


def check_store(db, watermark):
    # URI mode=ro must never create or mutate db.sqlite, even when absent.
    # O_NOFOLLOW guards only the final component: a symlinked
    # parent directory would redirect both the watermark read
    # and write outside the state dir. A symlinked grandparent
    # (the state dir above fleet/) redirects it just as surely
    # while the parent itself reads as a plain directory.
    # Refuse either outright.
    if watermark.parent.is_symlink() or watermark.parent.parent.is_symlink():
        raise ValueError("invalid watermark")
    with sqlite3.connect(
        db.resolve().as_uri() + "?mode=ro", uri=True, timeout=0.1
    ) as conn:
        count = conn.execute("select count(*) from ValidPaths").fetchone()[0]
    try:
        # Open first, then judge the opened file: checking lstat and
        # then read_text() leaves a swap window where a FIFO planted
        # between the two blocks the keeper forever, or a symlink
        # redirects the read. O_NONBLOCK makes opening a FIFO return
        # at once so the fstat below can refuse it; O_NOFOLLOW
        # refuses a symlink outright.
        fd = os.open(watermark, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        fd = None
    except OSError as exc:
        if exc.errno == errno.ELOOP:
            raise ValueError("invalid watermark") from exc
        raise
    if fd is not None:
        info = os.fstat(fd)
        # The keeper writes at most 13 bytes; a larger regular
        # file is corruption, and reading it whole before the
        # length check below would let a planted multi-GB file
        # exhaust memory. Judge before fdopen: wrapping a directory
        # fd raises IsADirectoryError instead of the refusal below.
        if not stat.S_ISREG(info.st_mode) or info.st_size > 64:
            os.close(fd)
            raise ValueError("invalid watermark")
        with os.fdopen(fd, "rb") as handle:
            raw = handle.read(65).decode().strip()
        # int() alone accepts "+1", "1_000" and non-ASCII digits; a
        # watermark in any of those shapes is corruption, not a count.
        # More than 12 digits is likewise not a ValidPaths count: it
        # would read as a permanent store collapse (and very long
        # digit strings trip int()'s conversion limit instead).
        if (
            not raw
            or len(raw) > 12
            or not all("0" <= ch <= "9" for ch in raw)
            or (len(raw) > 1 and raw.startswith("0"))
        ):
            # The keeper only ever writes canonical decimal; a leading
            # zero means another writer touched the watermark.
            raise ValueError("invalid watermark")
        high = int(raw)
    else:
        high = count
    if count * 4 < high * 3:
        return f"nix-store-collapse-FAILED(validpaths={count},watermark={high})"
    watermark.parent.mkdir(parents=True, exist_ok=True)
    if watermark.parent.is_symlink() or watermark.parent.parent.is_symlink():
        raise ValueError("invalid watermark")
    # Keeper invocations are serialized by the integration's flock.
    # The temp name is unique (mkstemp, O_EXCL): a pre-planted
    # symlink or directory at the old predictable ".tmp" name can
    # neither redirect the write nor block the update forever.
    fd, temp_name = tempfile.mkstemp(
        dir=watermark.parent, prefix=watermark.name + ".", suffix=".tmp"
    )
    temp = Path(temp_name)
    try:
        with os.fdopen(fd, "w") as handle:
            handle.write(str(max(high, count)) + "\n")
            # Flush to storage before the rename: without this a crash can
            # leave the renamed watermark empty, which then reads as
            # corruption and disables collapse detection until repaired.
            handle.flush()
            os.fsync(handle.fileno())
        temp.replace(watermark)
    except BaseException:
        temp.unlink(missing_ok=True)
        raise
    # And make the rename itself durable.
    dir_fd = os.open(watermark.parent, os.O_RDONLY)
    try:
        os.fsync(dir_fd)
    finally:
        os.close(dir_fd)
    return None


def assert_boot(home):
    checks = [
        (
            "symlink",
            lambda: (
                Path("/nix").is_symlink()
                and Path("/nix").resolve() == home / "nix-persist"
            ),
            "nix-ensure.sh",
        ),
        (
            "wrapper",
            lambda: os.access("/usr/local/bin/nix", os.X_OK),
            "install-nix-wrapper.sh",
        ),
    ]
    for name, healthy, script in checks:
        try:
            if not healthy():
                subprocess.run(
                    ["bash", str(home / "tools" / script)],
                    timeout=120,
                    check=True,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                if not healthy():
                    raise RuntimeError("post-repair assertion failed")
                print(f"nix-{name}-repaired")
        except Exception as exc:
            print(f"nix-{name}-FAILED({type(exc).__name__})")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()  # Strict parse BEFORE filesystem, subprocess or lock I/O.
    home = Path("/home/hatch")
    assert_boot(home)
    try:
        group, user = grp.getgrnam("nixbld"), pwd.getpwnam("nixbld1")
        if group.gr_gid != 993 or os.geteuid() != 0:
            raise ValueError("expected gid 993 and root repair context")
        for relative, perm in [
            (".", 1),
            ("nix-persist", 1),
            ("tools", 1),
            ("tools/taint-shim", 1),
            ("tools/taint-shim/taint_shim.so", 4),
        ]:
            path = home / relative
            try:
                result = check_acl(path, group.gr_gid, perm, user)
                if result:
                    print(result)
            except Exception as exc:
                print(f"nix-acl-missing-FAILED({path}:{type(exc).__name__})")
    except Exception as exc:
        print(f"nix-acl-missing-FAILED(identity:{type(exc).__name__})")
    try:
        result = check_store(
            home / "nix-persist/var/nix/db/db.sqlite",
            home / ".local/state/fleet/nix-validpaths.max",
        )
        if result:
            print(result)
    except sqlite3.OperationalError as exc:
        if "locked" in str(exc) or "busy" in str(exc):
            print("nix-store-check-skipped(busy)")
        else:
            print("nix-store-check-FAILED(database)")
    except Exception as exc:
        print(f"nix-store-check-FAILED({type(exc).__name__})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
