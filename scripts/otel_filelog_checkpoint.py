#!/usr/bin/env python3
"""OTel Collector filelogreceiver checkpoint / rotation checks (#25953).

A filelog pipeline only survives a Collector restart without
re-reading or skipping log lines when three things line up: the
receiver is bound to a persistent ``storage`` extension (the
``file_storage`` checkpoint), ``start_at`` is chosen deliberately
(``end`` skips pre-existing content on first sight, ``beginning``
replays it), and rotation is drained rather than abandoned -- a
renamed file still holds unread bytes between the checkpoint offset
and its final size, while a copy-truncated file shrinks below the
checkpoint offset and must restart from zero.

This module models that contract: pipeline-config findings, the
resume-offset decision after a restart, and the rotation-drain
accounting, so a verification template can assert all three without
a live Collector.
"""

from __future__ import annotations

import sys

START_AT_VALUES = ("beginning", "end")


def validate_pipeline(config: dict) -> list[str]:
    """Findings for a filelogreceiver pipeline config dict.

    Expected shape (subset of Collector YAML, already parsed)::

        {"receivers": {"filelog": {"include": [...], "storage": "file_storage",
                                   "start_at": "end"}},
         "extensions": {"file_storage": {"directory": "/var/lib/otel"}}}
    """
    findings: list[str] = []
    receivers = config.get("receivers") or {}
    filelog = None
    for name, body in receivers.items():
        if name == "filelog" or name.startswith("filelog/"):
            filelog = body or {}
            break
    if filelog is None:
        return ["no filelog receiver configured"]

    include = filelog.get("include") or []
    if not include:
        findings.append("filelog receiver has no include paths")

    storage = filelog.get("storage")
    if not storage:
        findings.append(
            "filelog receiver has no storage extension: offsets are "
            "in-memory only and a restart re-reads or skips lines"
        )
    else:
        extensions = config.get("extensions") or {}
        ext = extensions.get(storage)
        if ext is None:
            findings.append(
                f"storage extension {storage!r} is referenced but not defined"
            )
        elif not (ext or {}).get("directory"):
            findings.append(
                f"storage extension {storage!r} has no directory: "
                "checkpoint is not persisted to disk"
            )

    start_at = filelog.get("start_at", "end")
    if start_at not in START_AT_VALUES:
        findings.append(
            f"start_at {start_at!r} is invalid; must be one of {START_AT_VALUES}"
        )
    return findings


def resume_offset(
    checkpoint: dict | None, *, inode: int, size: int, start_at: str = "end"
) -> tuple[int, str]:
    """Offset to resume reading at after a restart.

    ``checkpoint`` is the persisted ``{"inode": int, "offset": int}``
    for this path, or None when no checkpoint survived.  Returns
    ``(offset, reason)``; the reason names which rule fired so a
    verification template can assert the intended path, not just a
    number that happens to match.
    """
    if size < 0:
        raise ValueError("file size cannot be negative")
    if start_at not in START_AT_VALUES:
        raise ValueError(f"start_at must be one of {START_AT_VALUES}")
    if checkpoint is None:
        if start_at == "end":
            return size, "no checkpoint; start_at=end skips existing content"
        return 0, "no checkpoint; start_at=beginning replays existing content"
    if checkpoint.get("inode") != inode:
        # Rotated (renamed + recreated) while down: the checkpoint
        # belongs to the old file.  The new file is read from the
        # start; draining the old one is rotation_drain's job.
        return 0, "inode changed since checkpoint; new file read from start"
    offset = checkpoint.get("offset", 0)
    if offset < 0:
        raise ValueError("checkpoint offset cannot be negative")
    if offset > size:
        return 0, "file truncated below checkpoint offset; restart from zero"
    return offset, "checkpoint survived restart; resume at persisted offset"


def rotation_drain(*, old_size: int, checkpoint_offset: int) -> dict:
    """Unread bytes left in a rotated-away file.

    Rename rotation: the old file keeps its final size, so anything
    between the checkpoint and EOF must be drained before the
    receiver switches to the new file, or those lines are lost.
    Copy-truncate rotation shows up as size < offset instead.
    """
    if old_size < 0 or checkpoint_offset < 0:
        raise ValueError("sizes and offsets cannot be negative")
    if checkpoint_offset > old_size:
        return {
            "mode": "copy-truncate",
            "unread_bytes": 0,
            "action": "reset offset to zero; truncated content is gone",
        }
    unread = old_size - checkpoint_offset
    return {
        "mode": "rename",
        "unread_bytes": unread,
        "action": "drain old file to EOF before switching"
        if unread
        else "fully drained; switch immediately",
    }


def main() -> int:
    good = {
        "receivers": {
            "filelog": {
                "include": ["/var/log/app/*.log"],
                "storage": "file_storage",
                "start_at": "end",
            }
        },
        "extensions": {"file_storage": {"directory": "/var/lib/otel"}},
    }
    findings = validate_pipeline(good)
    offset, _ = resume_offset({"inode": 7, "offset": 40}, inode=7, size=100)
    drain = rotation_drain(old_size=100, checkpoint_offset=40)
    print(
        f"otel_filelog_checkpoint: findings={findings} "
        f"resume_offset={offset} drain={drain}"
    )
    return 0 if not findings and offset == 40 and drain["unread_bytes"] == 60 else 1


if __name__ == "__main__":
    sys.exit(main())
