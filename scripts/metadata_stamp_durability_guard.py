#!/usr/bin/env python3
"""Guard core for #16096: stamped Metadata must survive restarts.

A stamp that lives only in process memory reads back fine until the
Worker restarts, then silently reverts. This core judges stamp records
against a restart epoch: every stamp must be marked durable, read back
at or after the restart with the same digest, and never regress epoch.
"""

from __future__ import annotations


def evaluate(stamps, restart_epoch):
    findings = []
    seen_epoch = {}
    for stamp in stamps:
        key = stamp.get("key")
        if not key:
            findings.append({"code": "stamp-without-key", "key": None})
            continue
        if not stamp.get("durable"):
            findings.append({"code": "stamp-not-durable", "key": key})
        if not stamp.get("value_digest"):
            findings.append({"code": "missing-digest", "key": key})
        elif (
            stamp.get("readback_digest")
            and stamp["readback_digest"] != stamp["value_digest"]
        ):
            findings.append({"code": "digest-mismatch", "key": key})
        readback = stamp.get("readback_epoch")
        if stamp.get("epoch", 0) < restart_epoch and (
            readback is None or readback < restart_epoch
        ):
            findings.append({"code": "stamp-lost-on-restart", "key": key})
        epoch = stamp.get("epoch", 0)
        if key in seen_epoch and epoch < seen_epoch[key]:
            findings.append({"code": "epoch-regression", "key": key})
        seen_epoch[key] = max(epoch, seen_epoch.get(key, epoch))
    return findings


def _self_check():
    ok = [
        {
            "key": "a",
            "epoch": 1,
            "durable": True,
            "value_digest": "d",
            "readback_digest": "d",
            "readback_epoch": 5,
        }
    ]
    assert evaluate(ok, restart_epoch=5) == []
    lost = [dict(ok[0], readback_epoch=None, readback_digest=None)]
    assert {f["code"] for f in evaluate(lost, 5)} == {"stamp-lost-on-restart"}
    print("metadata_stamp_durability_guard self-check ok")


if __name__ == "__main__":
    _self_check()
