# Research Supplement: Deprecation Policy & 5-Year World Longevity (Track I §10)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§10 _Component, Capability & Platform Deprecation Policy Without Stranding Worlds_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `I19` (Opt-in epoch compatibility — Rust Editions), `I20` (Version contract semantics — SemVer 2.0.0), `I21` (Machine-readable deprecation & sunset signaling — IETF RFC 9745 & RFC 8594)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track I §10 proposed a formal 5-stage deprecation lifecycle and a 5-year no-stranded-world guarantee so existing worlds, capabilities, and UI components keep running even as `id`'s Plaza ABI and platform surfaces evolve. This supplement anchors that lifecycle in [The Rust Edition Guide](https://doc.rust-lang.org/edition-guide/), [Semantic Versioning 2.0.0](https://semver.org/), [IETF RFC 9745 (The Deprecation HTTP Response Header Field)](https://datatracker.ietf.org/doc/html/rfc9745), and [IETF RFC 8594 (The Sunset HTTP Response Header Field)](https://datatracker.ietf.org/doc/html/rfc8594).

## 2. Opt-In Editions Without Ecosystem Splits (`I19`)

[The Rust Edition Guide](https://doc.rust-lang.org/edition-guide/) demonstrates how a platform can evolve breaking surface syntax and idioms every ~3 years without stranding older packages:

- **Per-Package Edition Declaration**: Each `app.toml` declares its `plaza_edition` (e.g., `"2026"`, `"2029"`). The host runtime lowers older editions onto the same internal IR/execution core so an older world and a newer world interoperate seamlessly in the same hub or P2P session.
- **Automated Migration Tooling**: Just as `cargo fix --edition` mechanically upgrades idiomatic code before an edition switch, `id` SHOULD pair every breaking component or capability deprecation with a deterministic AST/manifest codemod before advancing from Stage 2 (Deprecated) to Stage 3 (Migration Window).

## 3. Semantic Versioning & Capability Pinning (`I20`)

Under [Semantic Versioning 2.0.0](https://semver.org/), MAJOR bumps signal incompatible API changes, MINOR bumps add backwards-compatible functionality, and PATCH bumps deliver backwards-compatible fixes.

- **Content-Addressed Runtime Pinning**: Because `id` worlds are content-addressed Wasm/Roc artifacts referencing content-addressed schemas, a frozen world archived in `IDBUNDLE/2` format can pin its exact Plaza ABI `MAJOR.MINOR` adapter. Even after a deprecated capability stops being selectable for _new_ worlds, the host's compatibility shim preserves read/replay execution for archived worlds across the 5-year window.

## 4. Machine-Readable Deprecation & Sunset Headers (`I21`)

For REST, GraphQL, and federation endpoints exposed by `id` hubs, two IETF standards separate **warning** from **removal**:

| Standard                                                       | Header Field                                                          | Semantic Meaning                                                               | Mapping to Track I §10 Lifecycle                                                                      |
| -------------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| [IETF RFC 9745](https://datatracker.ietf.org/doc/html/rfc9745) | `Deprecation: @<unix-timestamp>` (+ `Link: <url>; rel="deprecation"`) | Indicates when a resource or capability became (or will become) deprecated     | Emitted during Stage 2 (Deprecated) & Stage 3 (Migration Window) alongside machine-readable docs link |
| [IETF RFC 8594](https://datatracker.ietf.org/doc/html/rfc8594) | `Sunset: <HTTP-date>` (+ `Link: <url>; rel="sunset"`)                 | Indicates the date after which the endpoint is expected to become unresponsive | Emitted during Stage 4 (Final Sunset Warning) before Stage 5 (Removal / Archive-Only Shim)            |

## 5. Primary Sources (Verified Live 2026-12-11)

- [The Rust Edition Guide](https://doc.rust-lang.org/edition-guide/)
- [Semantic Versioning 2.0.0](https://semver.org/)
- [IETF RFC 8594 — The Sunset HTTP Response Header Field](https://datatracker.ietf.org/doc/html/rfc8594)
- [IETF RFC 9745 — The Deprecation HTTP Response Header Field](https://datatracker.ietf.org/doc/html/rfc9745)
