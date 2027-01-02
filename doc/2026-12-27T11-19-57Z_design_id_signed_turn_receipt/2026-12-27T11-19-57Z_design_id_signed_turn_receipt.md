# Signed-turn receipts for deterministic game replay

Issue: [#32615](https://github.com/developing-today/code/issues/32615)

## Request

Keep the Tic-Tac-Toe package's versioned T2/T3 snapshots canonical, preserve valid legacy nine-cell restores, and make signed replay reject malformed genesis, a move attributed to the wrong side, and controls that change state without consuming exactly one player move. The ordinary UI still needs its Hint, Auto, Cpu, Reset, and Next controls.

## Decision

The package owns replay-specific validation and reports it through its existing structured `records` export. It adds an optional `signed_turn` object, version 1, with three fields:

- `snapshot_valid`: whether the current model began with an accepted restore input (fresh initialization is valid). Invalid restore input still falls back to a fresh match for UI compatibility, but the receipt keeps that fallback distinguishable.
- `next_mark`: the mark the package expects to move next.
- `accepted`: whether the latest update was one accepted duo move, with exactly one play and one changed board.

These receipt fields are transient and do not enter T2/T3 snapshots. The host checks `snapshot_valid` after genesis restore, compares any accepted non-empty genesis to the package's fresh initial snapshot, checks `next_mark` against each signed turn's role before update, and requires `accepted` after update. A changed snapshot alone is insufficient because assists and controls can change serialized state without executing a signed player turn. Packages without the optional receipt retain the existing generic changed-snapshot check; the host does not parse Tic-Tac-Toe snapshot bytes.

Pointer taps remain valid package moves when they resolve to one cell; presses, drags, off-board clicks, and non-turn controls remain available to the local UI but do not satisfy the signed-turn receipt.

## Verified when

- Valid legacy initial restore and canonical T2/T3 round trips preserve exact bytes.
- Malformed legacy/T2/T3 inputs still display a fresh match and report `snapshot_valid: false`.
- A signed lineage rejects malformed fallback genesis, a role that does not match `next_mark`, ignored actions, and snapshot-changing controls such as Hint, Auto, Cpu, Reset, and Next.
- The Android drag/tap test still proves that the drag plays nothing and the tap plays one center cell with the full view intact.
- `cargo test --locked -p id --lib boards::tests`, the targeted Android `live_session` test, and `nix flake check ./pkgs/id/ -L --keep-going` pass on a current-main-based branch.

## Rollout status — 2026-12-27

The Roc package test run and pinned program WASM build passed on Fleet run `52096809729`. Focused Rust replay, Android remote, and full Nix verification are still pending a terminal run on this branch; the first focused Rust attempt stopped before tests at the separate `id-events` compile blocker tracked by #32700.

---

## 2026-12-27T12-00-51Z Update: final branch verification and PR

The final branch's Roc source tests passed (183 tests) and the program WASM was rebuilt on Fleet run `52103068850`; SHA-256 is `d6de722070273756b1d80f2aac83040649c780355d72a4c24936dd29accfeaf6`. Draft PR #32813 is open. The focused Rust board test run `52102268585` stopped during compilation on unrelated E0308 errors in `src/graph/names.rs` and `src/graph/storage.rs`, before the board tests ran. Android `live_session` run `52104305245` and full Nix run `52104498547` remain in progress; neither is claimed green yet.

---

## 2026-12-27T12-12-26Z Update: Android verified; full Nix pending

Android live-session run `52104305245` reached terminal success with 2 tests passed, including the translated drag/tap oracle. The focused board run `52102268585` still failed during unrelated graph-test compilation before the board tests executed. Full Nix run `52104498547` is still in progress; the official current-main run `52098856849` is also pending at an older head. Draft PR #32813 remains open and does not close #32615.
