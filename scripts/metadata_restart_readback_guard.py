#!/usr/bin/env python3
"""Stamped-Metadata restart readback guard (#16096).

The hosted Worker wired an in-memory FixtureMetadataStore, so an
isolate restart silently lost every stamped row while the GitHub item
remained. This pure core pins the acceptance distinctions: fixture /
in-memory wiring is a not-durable finding before any traffic; a stamp
is only proven by exact-JSON readback after restart; a missing row
after restart is data loss, not an empty store; a forced DB failure
must surface metadata_inserted=false with healing, never a silent ok.
"""

DURABLE_KINDS = {"d1", "durable"}


def judge_wiring(store_kind, authenticated_create_enabled):
    if store_kind in DURABLE_KINDS:
        return "ok", ""
    if authenticated_create_enabled:
        return "not-durable-live", (
            "authenticated create enabled on %r store; restart loses "
            "stamped rows" % (store_kind,)
        )
    return "not-durable", (
        "store %r is not durable; live readback required before "
        "enabling authenticated create" % (store_kind,)
    )


def judge_readback(written, read_after_restart):
    if written is None:
        return "error", "nothing was written"
    if read_after_restart is None:
        return "data-loss", "stamped row missing after restart"
    if read_after_restart != written:
        return "diverged", "readback JSON differs from written record"
    return "ok", ""


def judge_insert_failure(metadata_inserted, healing_scheduled):
    if metadata_inserted:
        return "ok", ""
    if healing_scheduled:
        return "healing", "insert failed; ingestion healing scheduled"
    return "silent-loss", (
        "metadata_inserted=false with no healing is silent data loss"
    )


def _self_check():
    assert judge_wiring("fixture", True)[0] == "not-durable-live"
    assert judge_wiring("d1", True)[0] == "ok"
    assert judge_readback({"a": 1}, None)[0] == "data-loss"
    assert judge_readback({"a": 1}, {"a": 1})[0] == "ok"
    assert judge_insert_failure(False, False)[0] == "silent-loss"
    print("metadata_restart_readback_guard self-check ok")


if __name__ == "__main__":
    _self_check()
