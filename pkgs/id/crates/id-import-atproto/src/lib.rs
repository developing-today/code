//! Read-only AT Protocol ingestion for `id` — slice 1 of #13787.
//!
//! What this crate does, end to end:
//!
//! 1. **Resolve** a handle or DID to verified identity material
//!    ([`resolve`]): handles via DNS TXT / well-known with the
//!    bidirectional document check; `did:plc` by fetching and
//!    cryptographically verifying the PLC audit-log chain
//!    ([`plc`], the issue's recommended trust posture (b) — the directory
//!    is trusted only for availability); `did:web` from its
//!    `/.well-known/did.json`.
//! 2. **Read lightly** from the account's PDS ([`pds`]):
//!    `describeRepo` / `listRecords` / `getRecord` for display, and
//!    `getRepo` for the CAR that verification consumes.
//! 3. **Ingest verifiably** ([`repo::ingest_car`]): CAR v1 parsing
//!    ([`car`]), block-hash checks, commit signature verification
//!    against the DID document's repo key, `rev` monotonicity, and a
//!    full MST walk ([`mst`]) — records are only handed back once every
//!    check passes.
//! 4. **Emit provenance** ([`manifest`]): a manifest per ingest, with
//!    deletion marks when a later ingest shows a record has vanished
//!    upstream.
//!
//! Unknown lexicons ingest as opaque verbatim records — this crate never
//! interprets `app.bsky.*` or any other collection's contents.
//!
//! Deliberately **not** in this slice (named remainders on #13787):
//! applying records into id's store/events or a CLI surface, live follow
//! (`subscribeRepos` / Jetstream), and blob fetching. Transport is
//! injected throughout, so the crate does no network I/O itself.

pub mod car;
pub mod cbor;
pub mod cid;
pub mod did;
pub mod error;
pub mod manifest;
pub mod mst;
pub mod pds;
pub mod plc;
pub mod repo;
pub mod resolve;

pub use cid::Cid;
pub use did::AtprotoKey;
pub use error::{Error, Result};
pub use manifest::ProvenanceManifest;
pub use repo::VerifiedRepo;
pub use resolve::ResolvedIdentity;
