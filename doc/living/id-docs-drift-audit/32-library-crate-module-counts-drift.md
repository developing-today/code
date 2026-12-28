# ID Docs Drift Audit — Slice 32: Numeric Module, Workspace, and Chapter Counts

- **Snapshot commit**: `5f5ee18475e1238597a786d404ac844640f93028`
- **Generated (UTC)**: `2026-12-19T12:41:00Z`
- **Tracking**: Refs #27633 (parent epic #27623), Refs #20785, Refs #20792
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (2026-12-27 at `3a143261a7`)**: Workspace crate and top-level `pub mod` counts in `pkgs/id/crates/*/src/lib.rs` have grown further since the `5f5ee18475` snapshot:
>
> - **Workspace crate count**: `pkgs/id/crates/` now contains **32** crate directories (including `pkgs/id/crates/id-currency-registry/src/lib.rs` with `6` top-level `pub mod`).
> - **Live `lib.rs` top-level `pub mod` counts at `3a143261a7`**: `id-store` = **100** (up from 91), `id-sync` = **55** (up from 41), `id-worlds` = **84** (up from 74), `id-web` = **14** (up from 11), `id-core` = **122**, `id-caps` = **81**, `id-events` = **15**, `id-directory` = **17**.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/library/crates.md` (all 30 crate/package `pub mod` count lines), `pkgs/id/book/library/worlds-and-caps.md:13`, `pkgs/id/book/research/surface-coverage.md:12`, `pkgs/id/book/reference/app-witnesses.md:293`
- **Issue-body path note**: Issue #27633 references `pkgs/id/book/reference/crates.md`, which does not exist; the live crate index is `pkgs/id/book/library/crates.md`.
- **Verdicts**: `24` holds (crate entries in `crates.md`) | `6` drifted module-count lines (5 unique crates) | `2` drifted workspace/chapter count lines

## Drifted Module Counts (`lib.rs` Top-Level `pub mod` vs Book)

| ID      | Doc `file:line`                              | Crate       | Claimed | Actual `lib.rs` | Delta | Evidence (added modules since prior baseline)                                                                                 |
| ------- | -------------------------------------------- | ----------- | ------- | --------------- | ----- | ----------------------------------------------------------------------------------------------------------------------------- |
| `MC-01` | `pkgs/id/book/library/crates.md:32`          | `id-store`  | `88`    | `91`            | `+3`  | `graph_live_feed`, `replay_graph`, `graph_live_sub` (added post-`25b71769f6`, incl. `56f9e2ae46`, `58cb24e41b`, `b7123bb07a`) |
| `MC-02` | `pkgs/id/book/library/crates.md:38`          | `id-sync`   | `39`    | `41`            | `+2`  | `pio` (`69bdfbc503`), `replay` (`b7123bb07a`)                                                                                 |
| `MC-03` | `pkgs/id/book/library/crates.md:42`          | `id-worlds` | `73`    | `74`            | `+1`  | `kitty_fastpath` present in `pkgs/id/crates/id-worlds/src/lib.rs`, absent from book                                           |
| `MC-04` | `pkgs/id/book/library/worlds-and-caps.md:13` | `id-worlds` | `73`    | `74`            | `+1`  | Explicit list omits `` `kitty_fastpath` ``                                                                                    |
| `MC-05` | `pkgs/id/book/library/crates.md:44`          | `id-web`    | `10`    | `11`            | `+1`  | `idempotency` present in `pkgs/id/crates/id-web/src/lib.rs`, absent from `crates.md:44`                                       |
| `MC-06` | `pkgs/id/book/library/crates.md:52`          | `id-render` | `13`    | `14`            | `+1`  | `accesskit_preview` absent from `crates.md:52` (also note `translatability` added in `git diff 25b71769f6..HEAD`)             |

### Verified Holding Entries (Spot-Checked False-Positive Guards)

- `pkgs/id/book/library/crates.md:46` (`id-cli`): claims `20 public modules: 17 file-backed plus 3 inline bridge modules (blob_gate, groups, local_events)` — **holds** (17 top-level `pub mod ...;` lines in `pkgs/id/crates/id-cli/src/lib.rs`).
- `pkgs/id/book/library/crates.md:74` (`id-firmware`): claims `2 public modules` at `pkgs/id/firmware/` outside `crates/` — **holds** (`pkgs/id/firmware/src/lib.rs` exists with 2 top-level `pub mod` declarations).
- Remaining 23 entries in `pkgs/id/book/library/crates.md` (lines 28–30, 34–36, 40, 48–50, 54–72, 76–86) match their `src/lib.rs` top-level `pub mod` counts verbatim (`id-core`: 103, `id-caps`: 71, `id-events`: 15, `id-groups`: 3, `id-directory`: 17, `id-config`: 11, `id-currency-registry`: 6, `id-import-notion`: 9, `id-import-atproto`: 16, `id-native-shell`: 11, `id-hw-shell`: 0, `id-tui-shell`: 11, `id-client`: 4, `id-pg`: 0, `id-grants`: 2, `id-android-remote`: 1, `id-bevy-bridge`: 7, `id-bevy-presenter`: 7, `id-platform-html`: 0, `id-platform-gopher`: 0, `id-platform-gemini`: 2, `id-bridge-irc`: 2, `id-transport-nats`: 0).

## Workspace & Chapter Counts

| ID      | Doc `file:line`                                | Claim                                                              | Actual at `5f5ee18475`                                                                                                                                                                                    | Verdict             | Notes                                                   |
| ------- | ---------------------------------------------- | ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------- |
| `WC-01` | `pkgs/id/book/research/surface-coverage.md:12` | Cargo workspace has `17` packages (16 under `crates/` + root `id`) | `pkgs/id/Cargo.toml:23-56` lists **32** explicit `members` (30 under `crates/` + `firmware` + `examples/flock-rapier-replay`) = **33** packages including root `.` (Slice 30 recorded 31 at `a3765c349b`) | **drifted**         | Update or mark as historical snapshot.                  |
| `WC-02` | `pkgs/id/book/reference/app-witnesses.md:293`  | Historical run note cites `131 chapters`                           | `pkgs/id/book/` currently has **143** `.md` files (issue #27633 body cites `140`)                                                                                                                         | **historical note** | Dated test-run log; no edit required unless misleading. |

## Re-runnable Verification Method

- `for c in id-store id-sync id-worlds id-web id-cli id-render; do printf '%s: ' "$c"; grep -cE '^pub mod [a-zA-Z0-9_]+;' "pkgs/id/crates/$c/src/lib.rs"; done`
- `grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/firmware/src/lib.rs`
- `find pkgs/id/book -name '*.md' | wc -l`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`
