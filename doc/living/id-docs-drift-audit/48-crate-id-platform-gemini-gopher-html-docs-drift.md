# ID Docs-vs-Code Drift Audit: Slice 48 (`id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b15` (Series 3)
- **Base SHA:** `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`
- **Audited crates:**
  - `pkgs/id/crates/id-platform-gemini/` (`Cargo.toml`, `src/lib.rs`, `src/curator.rs`, `src/preflight/mod.rs`)
  - `pkgs/id/crates/id-platform-gopher/` (`Cargo.toml`, `src/lib.rs`)
  - `pkgs/id/crates/id-platform-html/` (`Cargo.toml`, `src/lib.rs`, `src/site_equivalents.rs`)
- **Summary:** 8 claims checked -- 8 holds, 0 drifted, 0 unverifiable.

## Claim Table

| #   | Source doc                                     | Claimed behavior / surface                                                                                                                                      | Code / artifact evidence at base SHA                                                                                             | Verdict |
| --- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-platform-gemini/Cargo.toml` & `src/lib.rs` | Standalone TLS 1.2/1.3 Gemini (`gemini://`) platform server (`roc-gemini`) and web-compat HTML gateway                                                          | Verified: depends on `rustls` (`tls12`, `ring`), `tokio-rustls`, `rcgen`, `id-platform-html`, `id-render`, `id-caps`, `id-core`  | HOLDS   |
| 2   | `id-platform-gemini/src/lib.rs`                | Submodules `curator` (`#18845` slice 2) and `preflight` (`IDEA-0452`/`IDEA-0539`/`IDEA-0579`)                                                                   | Exact match: `pub mod curator; pub mod preflight;` with `src/curator.rs` and `src/preflight/mod.rs`                              | HOLDS   |
| 3   | `id-platform-gemini/src/curator.rs`            | `gemini-viewer` curator exposes `CURATOR_HOLDER`, `PAGE_KIND`, `LINK_KIND`, `MAX_CAPTURE_BYTES`, `MAX_LINKS_PER_PAGE`, `CuratorDeclaration`, `DeclarationError` | All documented symbols exist in `src/curator.rs`                                                                                 | HOLDS   |
| 4   | `id-platform-gopher/Cargo.toml` & `src/lib.rs` | Standalone RFC 1436 Gopher platform server (`roc-gopher`) and semantic HTML web-compat gateway                                                                  | Verified: depends on `id-core` (`world`), `id-platform-html`, `id-render`, `tokio`; single-module crate (`src/lib.rs`)           | HOLDS   |
| 5   | `id-platform-html/Cargo.toml` & `src/lib.rs`   | Standalone zero-WASM semantic HTML5 + WASM-in-HTML platform (`roc-html`) served via `axum`                                                                      | Verified: depends on `axum = "0.8"`, `id-core` (`world`), `id-render`, `serde`, `serde_json`, `tokio` (no wasmtime/WASM runtime) | HOLDS   |
| 6   | `id-platform-html/src/lib.rs`                  | Lowers `<embed-slot kind="wasm">` to `<roc-wasm-app>` paired with `<noscript>` semantic fallback                                                                | Both `roc-wasm-app` and `noscript` lowering strings verified in `src/lib.rs`                                                     | HOLDS   |
| 7   | `id-platform-html/src/lib.rs`                  | Exports `pub mod site_equivalents` (`#21555`, `IDEA-0605`) for escaped SEO/OpenGraph/Atom `<head>` metadata and fail-closed public-anonymous spectator mode     | Exact match: `pub mod site_equivalents;` in `src/lib.rs`                                                                         | HOLDS   |
| 8   | `id-platform-html/src/site_equivalents.rs`     | Exposes `MetadataError`, `SiteMetadata`, `GuestAction`, `AnonymousError`, `AnonymousAccess`                                                                     | All 5 documented types exist in `src/site_equivalents.rs`                                                                        | HOLDS   |

## Drifts to Follow Up

None. All 8 checked claims across `id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` hold against `HEAD` at `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`.
