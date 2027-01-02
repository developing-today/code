# Research-Inventory Triage — Clients & Shells Part 3: Companion Protocol, Semantic/2, & Fantasy Consoles

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `clients-and-shells` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0448`, `IDEA-0453`, `IDEA-0491`, `IDEA-0537`, `IDEA-0547`, `IDEA-0552`, `IDEA-0577`, `IDEA-0578`, `IDEA-0584`, `IDEA-0585`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21541`, `#21535`, `#21537`, `#21492`, `#21484`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `acb754ef71`):** Core `id-render` semantic vocabulary tables, the first `id-worlds` Kitty fast-path slice, and the fantasy-console declaration corpus tracked in this triage file have landed in `pkgs/id/`:
>
> - **Deduped `#21535` (`IDEA-0577`, semantic markup vocabulary & custom GUI table):** `pkgs/id/crates/id-render/src/vocabulary.rs` (565 lines; `ElementSpec`, `NON_PORTABLE_KINDS`, `REGISTRY`, `lookup`, `is_portable_kind`, `UNIVERSAL_ATTRS`, `PRESENTATION_ATTRS`, `NAME_VALUED_ATTRS`, `FIELD_CONSTRAINT_KINDS`, `nearest_names`, `CONDITIONAL`, `PREDICATE_ATTRS`, `CONDITIONAL_EMBELLISHMENT`, `is_embellishment`) and `pkgs/id/crates/id-render/src/gui_table.rs` (133 lines; `DEFAULT_STATES`, `STATE_SETS`, `state_set`, `is_interactive_kind`, `missing_states`).
> - **Deduped `#21541` (`IDEA-0584`, Kitty graphics fast-path extensions first slice):** `pkgs/id/crates/id-worlds/src/kitty_fastpath.rs` (1,077 lines; `FastpathError`, `PixelFormat`, `ShmStep`, `ShmTransfer`, `FrameRect`, `encode_frame`, `encode_compose`, `encode_placeholder_query`, `PlaceholderSupport`, `parse_placeholder_reply`, `encode_virtual_placement`, `SYNC_BEGIN`, `SYNC_END`, `SYNC_QUERY`, `SyncSupport`, `parse_sync_reply`).
> - **Packet C3-A (`IDEA-0453`, `partially-landed`) & `IDEA-0491`:** 24 fantasy-console platform declaration manifests have landed under `pkgs/id/platforms/fantasy-console/` (including `minimal-profile.toml` 89 lines, `tic80.toml` 92 lines, `pyxel.toml` 95 lines, `wasm4.toml` 112 lines, `chip8.toml` 102 lines, and `pico8.toml` 91 lines), validated by `pkgs/id/platforms/fantasy-console/check_declarations.py` (868 lines) and `test_check_declarations.py` (718 lines); live app-host runtime wiring against those declarations remains open.
> - **Remaining scope:** Runtime host execution for fantasy-console declarations (`IDEA-0453` / `IDEA-0491`) and open issues `#21484`, `#21492`, `#21537`, and the companion wire protocol in `#21541` remain open.

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                                              | Target Packet / Existing Issue / Reason                                                                                                                                                         |
| ----------- | ---- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0448` | 3    | **Deduped -> open `#21541`**                             | Kitty terminal + companion-process two-process platform is covered by `#21541`.                                                                                                                 |
| `IDEA-0453` | 3    | **Clustered -> Packet C3-A**                             | Further fantasy consoles as platforms (TIC-80, WASM-4, Pyxel alongside Pico-8) exercising fixed capability declarations.                                                                        |
| `IDEA-0491` | 2    | **Flagged: `status=open-issue` (needs TOML issue link)** | Fantasy-console platform declarations (WASM-4, then CHIP-8) is already marked `status = "open-issue"` in `idea-inventory.toml` without an `issue` number field; backfill the GitHub issue link. |
| `IDEA-0537` | 2    | **Deduped -> open `#21541`**                             | Two-process Kitty + companion-process terminal platform is covered by `#21541`.                                                                                                                 |
| `IDEA-0547` | 3    | **Deduped -> open `#21484`**                             | OpenDoc/Bento compound-document part lifecycle, focus/menu negotiation, and crash-contained closure export is verbatim `#21484`.                                                                |
| `IDEA-0552` | 3    | **Deduped -> open `#21492`**                             | Inform/Glk semantic I/O gestalt negotiation and Quetzal portable snapshot profile is verbatim `#21492`.                                                                                         |
| `IDEA-0577` | 2    | **Deduped -> open `#21535`**                             | Reconciling `id-render` `#5849` `vocabulary.rs` with runtime `semantic/1` kinds and 10 fallthrough lowerers is verbatim `#21535`.                                                               |
| `IDEA-0578` | 2    | **Deduped -> open `#21537`**                             | `semantic/2` cross-platform component expansion (12 new portable kinds with 7-platform degradation) is verbatim `#21537`.                                                                       |
| `IDEA-0584` | 3    | **Deduped -> open `#21541`**                             | Kitty Graphics fast-path extensions (POSIX SHM `t=s`, dirty-rect `a=f`/`a=c`, sync output `?2026`, `CSI > 3 u`) is verbatim `#21541`.                                                           |
| `IDEA-0585` | 2    | **Deduped -> open `#21541`**                             | Two-process Companion Wire Protocol (`id-companion/1`, Unix/SHM, iroh RFC 9221 QUIC datagrams, escape firewall) is verbatim `#21541`.                                                           |

## 2. Issue-Ready Packets

### Packet C3-A: Additional fantasy-console platform declarations (TIC-80, Pyxel) extending WASM-4/CHIP-8

- **Proposed title**: `feat(id-platforms): add TIC-80 and Pyxel fantasy-console platform declarations as fixed-capability test targets`
- **Covers**: `IDEA-0453`
- **Problem statement**: Following the WASM-4 and CHIP-8 platform declarations (`IDEA-0491`), adding TIC-80 and Pyxel fixed-capability platform profiles stress-tests the generalized platform-declaration and conformance machinery across diverse tiny-console constraints.
- **Acceptance criteria**:
  1. Author TIC-80 and Pyxel platform declarations (fixed components, fixed capability sets, input bindings) and validate them against the platform conformance kit (`#21467`).

## 3. Fleet Schedule Registry Cross-Reference

Recurring CI and drift checks for `developing-today/code` are inventoried in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 — GitHub Actions schedules, L765–L886). At snapshot `786435d749c1b1f0e9b6306905203ab322dac6c3` (`2027-01-02T13:18:00Z`), Surface 4 registered `103/104` top-level `on.schedule` workflows across `199` `.github/workflows/*.yml` files (`.github/workflows/tofu-cloudflare.yml` unregistered). No client, platform-declaration, or workflow files were modified by this doc-only cross-reference.
