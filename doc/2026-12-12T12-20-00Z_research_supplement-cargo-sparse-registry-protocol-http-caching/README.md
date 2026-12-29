# Track I Supplement (I76-I78): Cargo Sparse Registry Protocol (RFC 2789) & HTTP Conditional Caching

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Rust/Cargo Toolchain, Build Systems & Packaging) -- `I76`, `I77`, `I78`
- **Created**: 2026-12-12T12:20:00Z

## 1. Scope & Motivation

Prior to Rust 1.68.0, Cargo's default git registry protocol cloned and updated
an entire Git repository indexing every version of every crate in a registry,
producing multi-second or multi-minute index sync delays in fresh CI containers.
Cargo's HTTP-based sparse registry protocol (RFC 2789, stabilized in Rust 1.68.0
and made the crates.io default in Rust 1.70.0) downloads only the individual
index files needed for the current dependency graph over HTTP/2.

## 2. Protocol Mechanics, Caching & Authentication (`I76`)

| Mechanism                    | Specification Behavior                                                                                                                                                                      | Operational Effect                                                                                |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| **Index URL (`sparse+`)**    | Uses `sparse+https://...` prefix (e.g., `sparse+https://index.crates.io/`) or `[registries.crates-io] protocol = "sparse"`                                                                  | Fetches per-crate index files on demand instead of cloning the full git index                     |
| **Conditional HTTP Caching** | Captures `ETag` or `Last-Modified`; revalidates via `If-None-Match` or `If-Modified-Since` for `304 Not Modified` (`ETag` takes precedence if both exist)                                   | Eliminates redundant payload downloads on warm caches; benefits strongly from HTTP/2 multiplexing |
| **Private Registry Auth**    | Fetches `config.json` first; on HTTP `401`, retries with credentials and checks `www-authenticate` `Cargo login_url="..."`; private registries set `"auth-required": true` in `config.json` | Supports authenticated private sparse registries without exposing crate metadata                  |
| **Nonexistent Crates**       | Registry returns HTTP `404 Not Found`, `410 Gone`, or `451 Unavailable For Legal Reasons`                                                                                                   | Signals missing or removed crates cleanly without treating the response as a transport error      |

Primary references:

- The Cargo Book -- Registry Index (Sparse Protocol, Caching, Authentication): https://doc.rust-lang.org/cargo/reference/registry-index.html
- The Cargo Book -- Registries (Alternate & Sparse Registries): https://doc.rust-lang.org/cargo/reference/registries.html
- Announcing Rust 1.68.0 (Sparse Protocol Stabilization): https://blog.rust-lang.org/2023/03/09/Rust-1.68.0/
- Inside Rust Blog -- Help test Cargo's new index protocol (RFC 2789): https://blog.rust-lang.org/inside-rust/2023/01/30/cargo-sparse-protocol/

## 3. Common Deployment & Registry Pitfalls (`I77`)

- **Stale CDN/Proxy Caching Without Invalidation**: Because sparse registries
  serve static per-crate JSON-lines files over HTTP, a CDN that caches index
  files without invalidating on publish causes `cargo update` to miss newly
  published crate versions until TTL expiry.
- **Serving Dual Git and Sparse URLs for a Private Registry**: Cargo records the
  registry URL verbatim in `Cargo.lock`. Offering both git and sparse URLs for
  an alternate registry splits lockfiles across teams; Cargo only performs
  transparent git-to-sparse URL substitution for `crates.io`.
- **HTTP/1.1 Bottlenecks**: Large dependency trees issue many small index
  fetches; disabling HTTP/2 on an internal registry proxy degrades cold-build
  resolution latency significantly.

## 4. Registry Configuration Guidelines for ID (`I78`)

1. **Standardize on Sparse Protocol Over HTTP/2**: Ensure all internal and
   external Cargo registries serve `sparse+https://` with HTTP/2 enabled and
   strong `ETag` headers for `304 Not Modified` revalidation.
2. **Choose One Canonical Protocol for Private Registries**: Standardize every
   developer and CI environment on a single canonical `sparse+https://` URL (or
   use `[source.<name>]` replacement) so `Cargo.lock` diffs stay stable.
3. **Wire Publish Hooks to CDN Cache Purge**: Invalidate the affected crate's
   prefix path (`<prefix>/<crate>`) on publish so downstream CI jobs observe new
   releases immediately.
   | Mechanism | Specification Behavior | Operational Effect |
   | --- | --- | --- |
   | **Index URL (`sparse+`)** | Uses `sparse+https://...` prefix (e.g., `sparse+https://index.crates.io/`) or `[registries.crates-io] protocol = "sparse"` | Fetches per-crate index files on demand instead of cloning the full git index |
   | **Conditional HTTP Caching** | Captures `ETag` or `Last-Modified`; revalidates via `If-None-Match` or `If-Modified-Since` for `304 Not Modified` (`ETag` takes precedence if both exist) | Eliminates redundant payload downloads on warm caches; benefits strongly from HTTP/2 multiplexing |
   | **Private Registry Auth** | Fetches `config.json` first; on HTTP `401`, retries with credentials and checks `www-authenticate` `Cargo login_url="..."`; private registries set `"auth-required": true` in `config.json` | Supports authenticated private sparse registries without exposing crate metadata |
   | **Nonexistent Crates** | Registry returns HTTP `404 Not Found`, `410 Gone`, or `451 Unavailable For Legal Reasons` | Signals missing or removed crates cleanly without treating the response as a transport error |
