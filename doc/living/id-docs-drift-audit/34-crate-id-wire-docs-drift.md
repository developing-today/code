# ID Docs Drift Audit -- Slice 34: Crate `id-wire` Docs and Book Contract

- **Snapshot commit**: `4de1626b2c3146453f5c253e2395598c1c0978ec`
- **Generated (UTC)**: `2026-12-29T02:54:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-wire/src/lib.rs:1-13` (crate module docs)
  - `pkgs/id/crates/id-wire/Cargo.toml:1-19` (package description, features, dependencies)
  - `pkgs/id/book/concepts/architecture.md:7,22,27,45`
  - `pkgs/id/book/development/layout.md:28`
  - `pkgs/id/book/library/crates.md:5,14,19,23,93`
  - `pkgs/id/book/library/facade.md:100`
- **Claims extracted**: `10`
- **Verdicts**: `10` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `WR-01` | `pkgs/id/book/library/crates.md:14,93`; `id-wire/src/lib.rs:1-13` | `id-wire` is a zero-default-dependency `#![no_std]` + `alloc` leaf crate with optional `serde` (`default-features = false, features = ["alloc", "derive"]`). | `pkgs/id/crates/id-wire/src/lib.rs:1,15`; `pkgs/id/crates/id-wire/Cargo.toml:14-19` (`default = []`, `serde = ["dep:serde"]`, optional `serde` with `alloc` + `derive`). | **holds** | None |
| `WR-02` | `pkgs/id/book/library/crates.md:5,93` | `id-wire` declares `0` public modules; the whole crate lives in `src/lib.rs`. | `pkgs/id/crates/id-wire/src/lib.rs` (0 `pub mod` declarations; single source file under `src/`). | **holds** | None |
| `WR-03` | `pkgs/id/book/library/crates.md:93` | Canonical `WireProfile::Thin` size constants: `THIN_MAX_FRAME_BYTES = 1024`, `THIN_MAX_DISPLAY_STRIP_BYTES = 768`, `ESP32_MAX_FRAME_RAM_STRIP_BYTES = 9_600`. | `pkgs/id/crates/id-wire/src/lib.rs:27,31,34` match verbatim; additional caps (`THIN_MAX_RESUME_TOKEN_BYTES = 64`, `THIN_MAX_PRESENCE_ITEMS = 32`, `THIN_MAX_ROOM_ID_BYTES = 128`, `THIN_MAX_LABEL_BYTES = 48`, `THIN_MAX_EXTENSIONS = 6`, `THIN_MAX_TLV_BYTES = 256`) at lines `37-52`. | **holds** | None |
| `WR-04` | `pkgs/id/book/library/crates.md:93`; `id-wire/src/lib.rs:6` | TLV extension keys span `0x0020..=0x0023` (`EXT_WIRE_PROFILE`, `EXT_QOS_TIER`, `EXT_SYNC_STATE`, `EXT_INTEREST_SCOPE`). | `pkgs/id/crates/id-wire/src/lib.rs:55,58,61,64` (`0x0020` through `0x0023`), emitted in `encode_thin_frame_ref` at `609-615` and decoded in `decode_thin_frame` at `891-925`. | **holds** | None |
| `WR-05` | `pkgs/id/book/library/crates.md:93` | Public API exports `ThinQos`, `ThinSyncState`, `ThinMessage`, `ThinFrame`, `ThinWireError`, `is_forbidden_id_char`, varint helpers, `encode_thin_frame`/`decode_thin_frame`, and pinned golden hex vectors. | `pkgs/id/crates/id-wire/src/lib.rs:73-82` (`THIN_VEC_SUBSCRIBE`, `THIN_VEC_CONFIRM`, `THIN_VEC_HEAD`, `THIN_VEC_STRIP`), `90-282` (types), `316` (`is_forbidden_id_char`), `445` (`push_varint`), `626` (`encode_thin_frame`), `822` (`decode_thin_frame`). | **holds** | None |
| `WR-06` | `pkgs/id/book/library/crates.md:14,93`; `layout.md:28` | `id-wire` has exactly 3 production dependents across the workspace: `id-sync` (enabling `serde`), `id-hw-shell`, and `id-firmware`. | `pkgs/id/crates/id-sync/Cargo.toml`, `pkgs/id/crates/id-hw-shell/Cargo.toml`, and `pkgs/id/firmware/Cargo.toml:29` depend on `id-wire`; no other workspace crate depends on `id-wire`. | **holds** | None |
| `WR-07` | `pkgs/id/book/concepts/architecture.md:7`; `crates.md:5,93` | `id-wire` is a workspace member outside `default-members`, pulled transitively via `id-sync`. | `pkgs/id/Cargo.toml:25` (in `workspace.members`), absent from `default-members` (`pkgs/id/Cargo.toml:69-95`), while `crates/id-sync` is in `default-members` at line `77`. | **holds** | None |
| `WR-08` | `pkgs/id/book/library/facade.md:100` | Nothing from `id-wire` is re-exported at `id::` paths on the root facade crate. | `pkgs/id/Cargo.toml` has no direct `id-wire` dependency; consumers name `id-wire` directly. | **holds** | None |
| `WR-09` | `pkgs/id/crates/id-wire/src/lib.rs:26-27` | Both encoding and decoding reject frames exceeding `THIN_MAX_FRAME_BYTES` (1024 bytes). | `encode_thin_frame_ref` checks `out.len() > THIN_MAX_FRAME_BYTES` at `src/lib.rs:619`; `decode_thin_frame` checks `bytes.len() > THIN_MAX_FRAME_BYTES` at `src/lib.rs:823`. | **holds** | None |
| `WR-10` | `pkgs/id/crates/id-wire/src/lib.rs:48-52` | Decoder enforces extension count (`THIN_MAX_EXTENSIONS = 6`) and aggregate TLV byte budget (`THIN_MAX_TLV_BYTES = 256`) before accepting a frame. | `decode_thin_frame` checks `ext_count > THIN_MAX_EXTENSIONS` at `src/lib.rs:862` and `total_tlv_bytes > THIN_MAX_TLV_BYTES` at `src/lib.rs:887`. | **holds** | None |

## Re-runnable Verification Method

- `grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-wire/src/lib.rs`
- `grep -rn 'id-wire' pkgs/id/Cargo.toml pkgs/id/crates/*/Cargo.toml pkgs/id/firmware/Cargo.toml`
- `cargo test -p id-wire --all-features`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`
