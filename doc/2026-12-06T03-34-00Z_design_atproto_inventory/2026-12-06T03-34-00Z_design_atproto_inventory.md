# File-backed atproto current inventory (#20355)

Evidence: [failing-first baseline](baseline-evidence.md), [verification and review](verification.md).

The snapshot → follow → show workflow must list the signed snapshot transformed by accepted normalized live operations, including after reopening the store.

Keep `manifest.json` as the last verified CAR provenance, unchanged by live operations. Persist a separate DID-bound `inventory.json` containing current record coordinates and CIDs; this is a mutable CID-checked mirror, not commit-signature/MST verification. Legacy stores seed the inventory from their manifest on first mutation. Listings use inventory when present and retain missing-file/CID mismatch errors. Validate bytes against supplied CIDs before storing.

Full CAR application must diff against current inventory while checking revision monotonicity against the last verified manifest, so it restores live-deleted/changed records and removes live-created records absent from the CAR. The public in-memory ingest API retains its existing manifest-diff semantics.

Inventory JSON publication uses same-directory temporary write/rename, like existing manifests. Record files and inventory are not a multi-file transaction: failed/interrupted writes remain detectable by CID/missing-file checks, not falsely labelled verified. Multi-writer locking, durable live replay cursor/revision, transactional event batches, and migrating stores already corrupted by older follow runs are outside this bounded fix.

**Verified when:** signed fixture CAR + normalized create/update/delete operations produce exactly the model's current records/CIDs after reopen and CLI show; subsequent CAR reconciles that state; tampering still errors; focused `id-import-atproto` tests pass remotely. A new subprocess integration test carries the regression and is registered in `.github/test-suite-registry.json`.

---

## 2026-12-06T03-47-00Z Discovery: retry repair

Review identified a publication-failure case: bytes can change before inventory publication fails. A later CAR must not call such files unchanged based only on metadata. Before diffing, the file store checks inventory CIDs against actual bytes; missing/mismatched files force a verified CAR put. Fault-injection coverage blocks inventory publication for both update and delete, then requires the next CAR to restore the signed map. This preserves detectable nontransactional failures without advancing provenance over an unrepaired mirror.

Model-based property coverage uses proptest 1 (already locked elsewhere in the workspace), added as an importer dev-dependency. Generated normalized operation sequences compare reopened inventory to an independent map after every step and then reconcile against a signed CAR.

---

## 2026-12-06T03-56-00Z Decision: batch CAR inventory publication

Parent review identified that publishing the entire inventory per CAR record would add quadratic JSON/filesystem overhead to full snapshots. A private file-only adapter now applies the fully verified CAR diff without per-record inventory reads/sorts/serialization, then publishes its complete inventory once, before snapshot provenance. Live mutations still publish per operation. The batch fault-injection test blocks inventory publication and verifies that all snapshot files were written first, the previous provenance/inventory remain unchanged, and a retry succeeds. No full-repo performance benchmark is claimed; inventory JSON I/O per successful CAR is structurally one load and one publication, independent of record count.
