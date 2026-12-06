# Partition-bound coordinator creation — oc-code-06

Issue: #3898; Fleet task 13810. Source contract: [jurisdiction design](../2026-11-01_design_id3397.md#partition-identity-world-identity-and-names).

## Scope

Provide a checked creation seam for the region handoff Coordinator. `Coordinator::new_for_world` accepts the catalog's `WorldRecord`, not a caller-derived world label. It refuses an unassigned world or a requested coordinator jurisdiction different from that record before initializing coordinator state. On success it retains the stored world binding for inspection.

This is a prerequisite API slice, **not live hosted shard enforcement**. No production caller currently constructs a region coordinator. The legacy `new` and journal-only `recover` APIs remain unbound for existing self-hosted users. Region names are not jurisdiction labels. This change does not fence handoffs, persist the binding in the coordinator journal, change account admission, enable guests, or establish a residency guarantee. A hosted integration must use checked creation and preserve/revalidate authority on recovery; it must not call legacy `recover` and assume the binding survived.

## Verification oracle

The equality model is: creation succeeds iff the world has a stored jurisdiction equal to the requested coordinator jurisdiction. Tests cover matching, mismatched, and unassigned world records; failure occurs before a coordinator is returned. The baseline branch `oc-code-06/3898-shard-jurisdiction` at `f8358394890` contains the permissive seam and regression, with mismatch expected to fail the test. Dispatch handle `fp_a11369ee2d5d0bf6033a90ad0fa79034` remains queued at record creation; no observed red or passing runtime result is claimed.

Command: `cargo test --locked --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib world::coordinator::tests::partition_bound`.

## Remaining work

Wire checked coordinator/shard creation to the hosted lifecycle when that production seam exists, make authority survive recovery, and reject cross-partition handoffs. Caller-authoritative admission and partition-qualified hosted catalog/storage remain separate #3898 criteria. The issue must stay open.
