# Research-Inventory Triage — Clients & Shells Part 3: Companion Protocol, Semantic/2, & Fantasy Consoles

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `clients-and-shells` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0448`, `IDEA-0453`, `IDEA-0491`, `IDEA-0537`, `IDEA-0547`, `IDEA-0552`, `IDEA-0577`, `IDEA-0578`, `IDEA-0584`, `IDEA-0585`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21541`, `#21535`, `#21537`, `#21492`, `#21484`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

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
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0448` | 3 | **Deduped -> open `#21541`** | Kitty terminal + companion-process two-process platform is covered by `#21541`. |
     | `IDEA-0453` | 3 | **Clustered -> Packet C3-A** | Further fantasy consoles as platforms (TIC-80, WASM-4, Pyxel alongside Pico-8) exercising fixed capability declarations. |
     | `IDEA-0491` | 2 | **Flagged: `status=open-issue` (needs TOML issue link)** | Fantasy-console platform declarations (WASM-4, then CHIP-8) is already marked `status = "open-issue"` in `idea-inventory.toml` without an `issue` number field; backfill the GitHub issue link. |
     | `IDEA-0537` | 2 | **Deduped -> open `#21541`** | Two-process Kitty + companion-process terminal platform is covered by `#21541`. |
     | `IDEA-0547` | 3 | **Deduped -> open `#21484`** | OpenDoc/Bento compound-document part lifecycle, focus/menu negotiation, and crash-contained closure export is verbatim `#21484`. |
     | `IDEA-0552` | 3 | **Deduped -> open `#21492`** | Inform/Glk semantic I/O gestalt negotiation and Quetzal portable snapshot profile is verbatim `#21492`. |
     | `IDEA-0577` | 2 | **Deduped -> open `#21535`** | Reconciling `id-render` `#5849` `vocabulary.rs` with runtime `semantic/1` kinds and 10 fallthrough lowerers is verbatim `#21535`. |
     | `IDEA-0578` | 2 | **Deduped -> open `#21537`** | `semantic/2` cross-platform component expansion (12 new portable kinds with 7-platform degradation) is verbatim `#21537`. |
     | `IDEA-0584` | 3 | **Deduped -> open `#21541`** | Kitty Graphics fast-path extensions (POSIX SHM `t=s`, dirty-rect `a=f`/`a=c`, sync output `?2026`, `CSI > 3 u`) is verbatim `#21541`. |
     | `IDEA-0585` | 2 | **Deduped -> open `#21541`** | Two-process Companion Wire Protocol (`id-companion/1`, Unix/SHM, iroh RFC 9221 QUIC datagrams, escape firewall) is verbatim `#21541`. |
