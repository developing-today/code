# Verification record — oc-code-07, #20355

## Focused implementation suite

- Commit: `3d1698a1e367bc546906344419904b50cedff9cc`.
- Portable run: `dezren39/fleet#47605445959`.
- URL: https://github.com/dezren39/fleet/actions/runs/47605445959
- Remote Linux GitHub Actions runner, terminal success.
- Command: `cargo test --manifest-path pkgs/id/Cargo.toml -p id-import-atproto`.
- Results: 53 unit tests passed; 4 integration tests passed (0 failed). The integration suite took 4.30s.
- Integration tests: `full_car_deletion_reports_original_cid_for_missing_file`, `full_car_repairs_failed_inventory_publication`, `snapshot_live_operations_reopen_show_and_reconcile`, `generated_live_sequences_match_model` (32 generated cases, reopening after every operation).
- First regression failure is recorded separately in [baseline-evidence.md](baseline-evidence.md).

## Batched inventory follow-up

The batched CAR adapter is independently reviewed and includes `full_car_batches_inventory_publication`. Follow-up run `dezren39/fleet#47605926006` targets code commit `bdb2246a9707b1b878b3a7f58b75a0ccfc7a392e`. URL: https://github.com/dezren39/fleet/actions/runs/47605926006 . Terminal success: 53 unit tests and 5 integration tests passed (0 failed), including publication batching, failure repair, deletion-CID preservation, CLI follow/show/reconcile, and generated model tests. Reused dependency cache restored successfully and saved under the new SHA; prior optional `fleet-output` artifact was absent but unnecessary.

## Review and static checks

- Own workhorse reviewer reviewed actual diff and approved after two fixes: force verified CAR restoration for file/inventory divergence; preserve original CID in deletion reports. Approved final batching adapter and retry regression as well.
- Parent independently reviewed the full PR diff and identified per-record JSON I/O as a full-repo regression risk. Private file-only batching eliminates that additional overhead: inventory JSON publication is once per full CAR, not once per record. No large-repo performance measurement is claimed.
- `rustfmt --edition 2024` on touched Rust files and `git diff --check` passed.
- Suite registry checker lists 47 pre-existing unrelated violations, none for the new `live_file_inventory.rs` target. New target registered against the existing id full-flake test venue.
- PR status-check readback: CodeRabbit and Proof skipped; no automatic PR test check, consistent with current CI policy. No whole-workspace `just check`, full Nix suite, network live relay, or durable cursor verification was run/claimed.
- Added importer dev-dependency `proptest = "1"`, reusing the workspace's existing locked package.
