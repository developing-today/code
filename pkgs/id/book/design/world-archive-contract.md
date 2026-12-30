# Design: the world-archive contract

This chapter is a design record: it states the contract for world archives — the signed exports and snapshot sets a world host writes — covering encryption custody, retention and deletion. It names its tracking issue, [#18856](https://github.com/developing-today/code/issues/18856), and its source, [Gap areas: versioning, governance, abuse, accessibility, discovery, backup, deprecation](../research/research-gaps.md) §6, which records the gap this contract closes: identity backup has deletion replay protection; world backup had no stated answer to "delete my world everywhere, including backups." The mechanics the contract governs — exports, snapshot sets, pruning and restore drills — are documented as shipped behaviour in [Backup, restore and data directories](../operations/backup-and-restore.md). The deletion semantics in §3 are **shipped**: the tombstone record and its read path (§3.3/§3.5's record leg) landed in `id-worlds::host_drill` (#18856 slice (i)); the delete operation (§3.1–§3.3, with the §3.5 drill-status deleted report) landed as `id-worlds::host_drill::delete_world` / `id host delete-world` (#18856 slice (ii)); the restore refusal (§3.4) landed as the tombstone check in `id-worlds::host::live::restore_export_dir` (#18856 slice (iii)); and the fixture (slice (iv)) is shipped as the `archive_delete_restore_refused_full_cycle` test in `id-worlds::host_drill`. The remaining unshipped obligations in §1 (cross-custody wrapping) and §2 (drill-gated retention) continue to use this record as the contract they are checked against.

## Terms

- **Archive**: one world export file (manual `id host export` output, or one snapshot set file under `<ROOT>/.snapshots/<WORLD>/`), signed with the host key.
- **Live state**: the world's directory under the host root — journal, checkpoints and module files.
- **Drill record**: the append-only `.drills.jsonl` lines written by `id host drill` and `id host drill-all`.

## 1. Encryption custody: signed, and where the confidentiality boundary sits

**Current state (verified on main).** A world archive is signed but not encrypted: the export code contains no encryption, and the archive's protection is its signature — import refuses a file signed by another key, a changed byte or a cut file. Identity backup is the opposite shape: the identity blob is the `id_core::key_envelope` v1 envelope (Argon2id + XChaCha20-Poly1305, wrapped client-side; the server cannot decrypt).

**The contract.**

- **At rest, under the host's own custody, signed-unencrypted is accepted.** Rationale, stated plainly so it can be argued with: an archive on the host's own disks sits beside the live journal it was exported from, which is also unencrypted; encrypting the copy while the original stays plain would protect against a narrower threat than it appears to. The signature is the load-bearing property at rest — it gives integrity and provenance, and import enforces both.
- **Custody of the signing key is part of the contract.** The host key (`<ROOT>/host.key`) is created readable by its owner only; an archive whose host key has leaked is treated as unsigned for trust decisions, because anyone holding the key can mint archives the import path will accept.
- **An archive that leaves the host's custody is wrapped before it travels.** When an archive is transferred to storage or a machine under different custody — the hosted backstop of [Design: the hosting-shape contract](hosting-shapes.md) is the standing example — it is wrapped with the identity key-envelope pattern (the recipient's envelope, as identity backup wraps its blob), so the transporting party holds bytes it cannot read. A signed-unencrypted archive is never the form that crosses a custody boundary.

## 2. Retention: what is kept, and what pruning may touch

The shipped snapshot surface already implements the policy mechanics: per-world or host-wide `--every` / `--keep N` / `--max-age` policies, the newest set always kept, a set replaced rather than duplicated when the journal has not grown, and pruning that removes whole set files and never touches a journal. The contract adds the rules those mechanics must satisfy:

- **At least one restorable set.** Retention counts only sets that restore. A set counts as restorable when a drill over it (or over the live state it was taken from, at the same journal head) has passed; a world whose newest set has never been drilled is in the state `id host drill-status` already alarms on — no recent passing drill — and pruning must not reduce a world to zero sets while that alarm stands.
- **Pruning is archive-only.** Pruning deletes set files; it never modifies a journal, a checkpoint or a drill record. (Shipped behaviour; stated here because deletion in §3 is the one operation allowed to reach further, and the two must not be conflated.)
- **Retention is per-world policy.** A hub holding many worlds keeps each world's sets under that world's policy; one world's retention pressure is never a reason to prune another world's sets below this section's floor.

## 3. Deletion: "delete my world everywhere"

Deleting a world is a stronger operation than pruning and is the half of the gap §6 names. When a world's owner deletes it, the deletion covers, in one operation:

1. **Live state.** The world's directory under the host root — journal, checkpoints, module files — is removed, and the host file no longer records the world.
2. **Archives.** Every snapshot set and every host-held export of the world is deleted. An archive the owner previously copied elsewhere is outside the host's reach; the contract's answer for those copies is the tombstone below, not a promise of remote erasure.
3. **A deletion tombstone.** Borrowing the identity side's prior art (identity backup's tombstone: `H(pub)` + final epoch, rejecting replay of anything older), the host records a tombstone for the world: its identity and the journal head at deletion. The tombstone is retained after the world is gone.
4. **Restore refuses a tombstoned world.** Import of an export whose world carries a tombstone at or beyond the export's journal head fails loudly — it does not resurrect the world, silently or otherwise. An export older than the tombstone's head is likewise refused: deletion is not undone by restoring an earlier state of the same world. (Re-founding a genuinely new world under a new identity is unaffected; the tombstone binds the deleted world's identity, not its name.)
5. **Drill records are appended to, never rewritten.** `.drills.jsonl` is append-only by design and deletion does not rewrite it: the deletion appends a tombstone line to the record, so the audit trail shows the world was drilled, then deleted — in that order. `drill-status` reports a tombstoned world as deleted, not as stale.

**Proof obligation (discharged).** The fixture that proves this section — archive a world, delete it, and show a restore attempt failing loudly after deletion while the same restore succeeds before it — is the `archive_delete_restore_refused_full_cycle` test in `id-worlds::host_drill` (#18856 slice (iv)), running against the existing drill harness, whose archive → restore half already existed. The tombstone record itself — `WorldTombstone`, bound from the export manifest's identity, entry head and journal digest, appended as a `kind: tombstone` line in `.drills.jsonl` that pre-tombstone drill lines still parse beside — is shipped (#18856 slice (i)); the delete operation (§3.1–§3.2) with the `drill-status` deleted report (§3.5) is shipped (#18856 slice (ii)): `delete_world` records the tombstone from a fresh signed export of the live journal before removing the snapshot sets, the live state and the host-file record; and the restore refusal (§3.4) is shipped (#18856 slice (iii)): `id-worlds::host::live::restore_export_dir` reads the export manifest first and refuses any world carrying a tombstone at or beyond the export's journal head, on both the direct CLI import and the running-host control path. This chapter remains the specification for the unshipped obligations in §1 and §2, not their evidence.

## What this contract is not

- **Not the drill schedule.** Pure restore-drill planning now ships separately in [`crates/id-worlds/src/host_drill_schedule.rs`](../../crates/id-worlds/src/host_drill_schedule.rs) (`DrillCadence`, `DueReason::{NeverDrilled, RetryAfterFailure, Cadence}`, tombstone exclusion, and alarm-first prioritization; #22982 / IDEA-0168, follow-up of #13744), while cross-host adoption of restored worlds remains a follow-up on #13744; this contract only consumes drill outcomes as retention evidence.
- **Not whole-node backup.** Node-level backup scope and the manual file-copy shape stay in [Backup, restore and data directories](../operations/backup-and-restore.md); this contract governs world archives wherever they are held.
- **Not cross-app capture.** Archives are per-world; capturing state across apps is outside this issue's scope.
## Canonical living specifications and CI

- **Archive & drill implementation:** [`host_drill.rs`](../../crates/id-worlds/src/host_drill.rs) (`WorldTombstone`, `delete_world`, `archive_delete_restore_refused_full_cycle`), [`host_drill_schedule.rs`](../../crates/id-worlds/src/host_drill_schedule.rs) (`DrillCadence`), and [`host/live.rs`](../../crates/id-worlds/src/host/live.rs) (`restore_export_dir`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
