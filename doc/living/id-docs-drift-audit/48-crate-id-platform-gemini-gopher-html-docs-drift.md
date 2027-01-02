# ID Docs-vs-Code Drift Audit: Slice 48 (`id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b15` (Series 3; re-audited in `b234`, `b246`, `b254`, `b263`, `b271`, `b277`)
- **Base SHA:** `fa7052e9f50c04833019754ad60ee6a9b466543d` (prior snapshot `36a514abb487e123eb3c80c4cf59a2014418422b`, initial `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`)
- **Re-audited (UTC):** `2027-01-02T17:20:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited crates:**
  - [`pkgs/id/crates/id-platform-gemini/Cargo.toml`](../../../pkgs/id/crates/id-platform-gemini/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-platform-gemini/src/lib.rs), [`src/curator.rs`](../../../pkgs/id/crates/id-platform-gemini/src/curator.rs), [`src/preflight/mod.rs`](../../../pkgs/id/crates/id-platform-gemini/src/preflight/mod.rs)
  - [`pkgs/id/crates/id-platform-gopher/Cargo.toml`](../../../pkgs/id/crates/id-platform-gopher/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-platform-gopher/src/lib.rs)
  - [`pkgs/id/crates/id-platform-html/Cargo.toml`](../../../pkgs/id/crates/id-platform-html/Cargo.toml), [`src/lib.rs`](../../../pkgs/id/crates/id-platform-html/src/lib.rs), [`src/site_equivalents.rs`](../../../pkgs/id/crates/id-platform-html/src/site_equivalents.rs)
- **Summary:** 8 claims checked -- 8 holds, 0 drifted, 0 unverifiable.

> **Status update (`fa7052e9f50c`, `2027-01-02T17:20:00Z`):** Re-audited statically against `fa7052e9f50c04833019754ad60ee6a9b466543d` (`compiled_by_producer: false`). All 8 claims continue to **hold** verbatim (`id-platform-gemini` exports `curator` and `preflight` at `src/lib.rs:21-22` with `rustls`/`tokio-rustls`/`rcgen`; `id-platform-gopher` remains a single-module RFC 1436 server; `id-platform-html` depends on `axum = "0.8"`, lowers `roc-wasm-app`/`noscript`, and exports `site_equivalents` at `src/lib.rs:32` with all 5 documented types). Reconciled Surface 4 parity (`doc/fleet-schedule-registry.md`, `1071` lines, heading `L792` previously `L766`): `106/107` top-level `on.schedule` workflows registered across `202` total workflows (`.github/workflows/tofu-cloudflare.yml` unregistered; `id-mark-assets.yml` registered at `L911`).

## Claim Table

| #   | Source doc                                     | Claimed behavior / surface                                                                                                                                      | Code / artifact evidence at base SHA                                                                                             | Verdict |
| --- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-platform-gemini/Cargo.toml` & `src/lib.rs` | Standalone TLS 1.2/1.3 Gemini (`gemini://`) platform server (`roc-gemini`) and web-compat HTML gateway                                                          | Verified: depends on `rustls` (`tls12`, `ring`), `tokio-rustls`, `rcgen`, `id-platform-html`, `id-render`, `id-caps`, `id-core`  | HOLDS   |
| 2   | `id-platform-gemini/src/lib.rs`                | Submodules `curator` (`#18845` slice 2) and `preflight` (`IDEA-0452`/`IDEA-0539`/`IDEA-0579`)                                                                   | Exact match: `pub mod curator; pub mod preflight;` (`src/lib.rs:21-22`) with `src/curator.rs` and `src/preflight/mod.rs`         | HOLDS   |
| 3   | `id-platform-gemini/src/curator.rs`            | `gemini-viewer` curator exposes `CURATOR_HOLDER`, `PAGE_KIND`, `LINK_KIND`, `MAX_CAPTURE_BYTES`, `MAX_LINKS_PER_PAGE`, `CuratorDeclaration`, `DeclarationError` | All documented symbols exist in `src/curator.rs`                                                                                 | HOLDS   |
| 4   | `id-platform-gopher/Cargo.toml` & `src/lib.rs` | Standalone RFC 1436 Gopher platform server (`roc-gopher`) and semantic HTML web-compat gateway                                                                  | Verified: depends on `id-core` (`world`), `id-platform-html`, `id-render`, `tokio`; single-module crate (`src/lib.rs`)           | HOLDS   |
| 5   | `id-platform-html/Cargo.toml` & `src/lib.rs`   | Standalone zero-WASM semantic HTML5 + WASM-in-HTML platform (`roc-html`) served via `axum`                                                                      | Verified: depends on `axum = "0.8"`, `id-core` (`world`), `id-render`, `serde`, `serde_json`, `tokio` (no wasmtime/WASM runtime) | HOLDS   |
| 6   | `id-platform-html/src/lib.rs`                  | Lowers `<embed-slot kind="wasm">` to `<roc-wasm-app>` paired with `<noscript>` semantic fallback                                                                | Both `roc-wasm-app` and `noscript` lowering strings verified in `src/lib.rs`                                                     | HOLDS   |
| 7   | `id-platform-html/src/lib.rs`                  | Exports `pub mod site_equivalents` (`#21555`, `IDEA-0605`) for escaped SEO/OpenGraph/Atom `<head>` metadata and fail-closed public-anonymous spectator mode     | Exact match: `pub mod site_equivalents;` in `src/lib.rs:32`                                                                      | HOLDS   |
| 8   | `id-platform-html/src/site_equivalents.rs`     | Exposes `MetadataError`, `SiteMetadata`, `GuestAction`, `AnonymousError`, `AnonymousAccess`                                                                     | All 5 documented types exist in `src/site_equivalents.rs`                                                                        | HOLDS   |

## Drifts to Follow Up

None. All 8 checked claims across `id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` hold against `HEAD` at `fa7052e9f50c04833019754ad60ee6a9b466543d`.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md) — Surface 4 GitHub Actions schedules (`L792`, `1071` lines) re-verified at `fa7052e9f50c` (`2027-01-02T17:20:00Z`): `106/107` top-level `on.schedule` workflows registered across `202` total workflows (`1` unregistered: [`.github/workflows/tofu-cloudflare.yml`](../../../.github/workflows/tofu-cloudflare.yml), cron `23 9 * * *` UTC; note Surface 4 heading at `L792` still reads `(98 entries)`); `.github/workflows/pm-scheduled.yml` triggers on `workflow_call` (`L24`) and `workflow_dispatch` (`L41`) with no `on.schedule`, and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is registered at `L911` (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../patch-series-exchange.md) — Flat `r3` producer exchange contract.
