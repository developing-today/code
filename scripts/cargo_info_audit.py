"""Offline ``cargo info`` dependency-audit planning (#25941).

The audit inspects resolved crate metadata without mutating
``Cargo.lock``.  Flag choice: ``--locked --offline`` (per the issue
title) rather than ``--frozen``.  ``--frozen`` is exactly
``--locked`` + ``--offline`` combined, but spelling both out keeps
each guarantee visible in CI logs: ``--locked`` fails instead of
updating the lockfile when it is out of date, and ``--offline``
forbids network access so the audit runs against the locked,
already-cached registry.  MSRV-aware resolution: cargo's resolver
honours each package's ``rust-version`` when selecting versions for
the workspace MSRV, so metadata reported by ``cargo info`` under
``--locked`` describes the versions the MSRV toolchain would build,
not merely the newest published ones.
"""

from __future__ import annotations

import hashlib
import re

_CRATE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]*$")
_VERSION_RE = re.compile(r"^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$")

MSRV_NOTE = (
    "cargo info runs with --locked --offline: the lockfile is never "
    "updated and no network is used; version selection already "
    "honoured rust-version (MSRV) during resolution, so reported "
    "metadata matches what the MSRV toolchain builds."
)


def audit_command(crate: str, version: str | None = None) -> list[str]:
    """Return the offline, lock-preserving ``cargo info`` argv."""
    if not _CRATE_RE.match(crate):
        raise ValueError(f"invalid crate name: {crate!r}")
    spec = crate
    if version is not None:
        if not _VERSION_RE.match(version):
            raise ValueError(f"invalid version: {version!r}")
        spec = f"{crate}@{version}"
    return ["cargo", "info", spec, "--locked", "--offline"]


def lockfile_digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def verify_lock_unchanged(before: bytes, after: bytes) -> bool:
    """True iff Cargo.lock is byte-identical across the audit step."""
    return lockfile_digest(before) == lockfile_digest(after)


def _version_tuple(text: str) -> tuple[int, ...]:
    parts = text.strip().split(".")
    if not parts or any(not p.isdigit() for p in parts):
        raise ValueError(f"invalid version: {text!r}")
    return tuple(int(p) for p in parts)


def msrv_compatible(crate_rust_version: str | None, workspace_msrv: str) -> bool:
    """A crate with no declared rust-version is assumed compatible."""
    if crate_rust_version is None:
        return True
    have = _version_tuple(crate_rust_version)
    want = _version_tuple(workspace_msrv)
    width = max(len(have), len(want))
    have += (0,) * (width - len(have))
    want += (0,) * (width - len(want))
    return have <= want


def plan_audit(crates: list[str]) -> dict:
    """Build the audit plan: one command per crate plus the MSRV note."""
    if not crates:
        raise ValueError("audit plan needs at least one crate")
    return {
        "commands": [audit_command(c) for c in crates],
        "msrv_note": MSRV_NOTE,
        "lockfile_must_not_change": True,
    }
