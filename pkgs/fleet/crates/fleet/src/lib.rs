//! Library surface for the `fleet` multicall binary crate.
//!
//! The crate is primarily a binary (`src/main.rs`, one `[[bin]]`
//! target). This library target exists so `cargo test -p fleet
//! --lib ...` resolves: it exposes the `id` domain module closure
//! whose unit tests (notably the `id_serve` envelope golden tests,
//! #16326) must be selectable without building the whole multicall
//! binary harness.
//!
//! Only the modules the `id` domain references via `crate::` live
//! here (`id_key`, `id_postcard`, `id_proxy`, `id_serve`); every
//! module is gated on the same `id` feature as the binary's own
//! `mod` declarations, so feature-combination builds (notably
//! `--no-default-features` for the connect variant) see an empty
//! library that still compiles.
//!
//! The `generate` module (GEN-01, #18642) is library-only: the typed,
//! in-memory generation contract later generator slices consume. It is
//! gated on its own `generate` feature, in the full variant only, and
//! has no CLI verb yet.
//!
//! The `version_core` module (#25900) is the version algebra of the
//! landed spec (doc/2026-12-15T12-07-22Z_design_version-algebra):
//! pure std-only computation over tag records, so it is exposed
//! ungated — it compiles into every variant's library unchanged.

pub mod deploy_host;
#[cfg(feature = "enroll")]
pub mod enroll;
#[cfg(feature = "generate")]
pub mod generate;
#[cfg(any(feature = "enroll", feature = "host"))]
pub mod host_creds;
#[cfg(feature = "host")]
pub mod host_telemetry;
#[cfg(feature = "id")]
pub mod id_key;
#[cfg(feature = "id")]
pub mod id_postcard;
#[cfg(feature = "id")]
pub mod id_proxy;
#[cfg(feature = "id")]
pub mod id_serve;
#[cfg(feature = "id")]
pub mod iroh_identity;
#[cfg(feature = "mcp-serve")]
pub mod mcp;
pub mod qr;
#[cfg(feature = "mcp-http")]
pub mod rehost_census;
pub mod version_core;
