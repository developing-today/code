#!/usr/bin/env python3
"""OTel filelogreceiver on_truncate / polls_to_archive policy (#27230).

Complements otel_filelog_checkpoint.py (#25953, restart resume):
this module covers the two knobs that decide what happens when a
tailed file shrinks in place and how long rotated files stay
tracked. ``on_truncate`` must be chosen explicitly and must match
the rotation mode: copy-truncate rotation needs ``read_whole_file``
(or ``read_new`` when re-reading the head is unacceptable), while
rename rotation must not silently ``ignore`` truncation, which
would strand offsets past EOF. ``polls_to_archive`` only helps when
a persistent ``storage`` extension is attached; without one the
archive window resets on restart and offsets older than the
in-memory generations are lost.
"""

from __future__ import annotations

import sys

ON_TRUNCATE_VALUES = ("ignore", "read_whole_file", "read_new")
ROTATION_MODES = ("copy_truncate", "rename", "none")
MIN_POLLS_TO_ARCHIVE = 3


def validate_receiver(name: str, body: dict, rotation: str) -> list[str]:
    findings: list[str] = []
    if rotation not in ROTATION_MODES:
        return [f"{name}: unknown rotation mode {rotation!r}"]
    on_truncate = body.get("on_truncate")
    if on_truncate is None:
        findings.append(
            f"{name}: on_truncate not set; default ignore strands "
            "offsets past EOF after truncation"
        )
    elif on_truncate not in ON_TRUNCATE_VALUES:
        findings.append(
            f"{name}: on_truncate {on_truncate!r} not one of {ON_TRUNCATE_VALUES}"
        )
    elif rotation == "copy_truncate" and on_truncate == "ignore":
        findings.append(
            f"{name}: copy-truncate rotation with on_truncate=ignore "
            "loses every line written before the offset is passed again"
        )
    elif rotation == "rename" and on_truncate == "read_whole_file":
        findings.append(
            f"{name}: rename rotation with on_truncate=read_whole_file "
            "re-reads the new file from byte 0 on any shrink; use read_new"
        )
    polls = body.get("polls_to_archive")
    if polls is not None:
        if not isinstance(polls, int) or isinstance(polls, bool) or polls < 0:
            findings.append(f"{name}: polls_to_archive must be a non-negative int")
        elif polls < MIN_POLLS_TO_ARCHIVE:
            findings.append(
                f"{name}: polls_to_archive={polls} below {MIN_POLLS_TO_ARCHIVE}; "
                "rotated files drop out of tracking too early"
            )
        if not body.get("storage"):
            findings.append(
                f"{name}: polls_to_archive set without a storage extension; "
                "the archive window does not survive restart"
            )
    elif rotation != "none":
        findings.append(
            f"{name}: polls_to_archive unset under {rotation} rotation; "
            "reader offsets survive only the default poll generations"
        )
    return findings


def validate_config(config: dict, rotation: str) -> list[str]:
    findings: list[str] = []
    receivers = config.get("receivers") or {}
    found = False
    for name, body in receivers.items():
        if name == "filelog" or name.startswith("filelog/"):
            found = True
            findings.extend(validate_receiver(name, body or {}, rotation))
    if not found:
        findings.append("no filelog receiver in config")
    extensions = config.get("extensions") or {}
    for name, body in receivers.items():
        storage = (body or {}).get("storage")
        if storage and storage not in extensions:
            findings.append(f"{name}: storage {storage!r} not defined in extensions")
    return findings


def main() -> int:
    good = {
        "receivers": {
            "filelog": {
                "on_truncate": "read_whole_file",
                "polls_to_archive": 5,
                "storage": "file_storage",
            }
        },
        "extensions": {"file_storage": {"directory": "/var/lib/otel"}},
    }
    assert validate_config(good, "copy_truncate") == []
    bad = {"receivers": {"filelog": {"on_truncate": "ignore"}}}
    assert len(validate_config(bad, "copy_truncate")) == 2
    print("otel_filelog_truncate_policy self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
