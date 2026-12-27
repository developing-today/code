//! Read-only AT Protocol ingestion for `id` (#13787, slices 1–5).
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
//! 5. **Apply into a store** ([`apply`], slice 2): a verified ingest is
//!    written into an injected [`apply::RecordStore`] — verbatim record
//!    blocks put, upstream deletions honoured by removing the local
//!    copy — with a file-backed store ([`store_file`]) and a CLI binary
//!    (`id-import-atproto apply|show`) as the shipped surfaces.
//! 6. **Enumerate blob references** ([`blobs`], slice 3): the blob
//!    objects stored records point at, with paths, CIDs and declared
//!    mime types/sizes — reference-only accounting for what a mirror
//!    does not yet hold.
//! 7. **Fetch blobs** ([`blobs::fetch_missing_blobs`], slice 4): pull
//!    the referenced blobs the store lacks from the account's PDS
//!    through the injected transport, verifying each blob's bytes hash
//!    to the CID that referenced it before storing them in a
//!    [`blobs::BlobStore`] (file-backed in [`store_file`]).
//!
//! Unknown lexicons ingest as opaque verbatim records — this crate never
//! interprets `app.bsky.*` or any other collection's contents.
//!
//! 8. **Follow live** ([`live`], slice 5): parse relay
//!    `subscribeRepos` firehose frames and Jetstream JSON events into
//!    normalized repo ops and apply them into the same store —
//!    per-account filtered, CID-checked, `rev`/`seq`-monotonic, with
//!    deletions honoured. Firehose commits can also be verified
//!    ([`live_verify`]): given the account's signing key, each commit's
//!    signature is checked and every op is looked up in the signed MST
//!    before it is applied. Jetstream events carry no proof and stay on
//!    the light, CID-checked path, and the full CAR ingest remains the
//!    anchor for completeness (see the [`live`] and [`live_verify`]
//!    module docs for the trust posture). The follow's
//!    progress — last applied `rev` and resume cursor — is persisted
//!    per DID in the file store, separately from the verified
//!    snapshot manifest, so a restarted follow resumes its ordering
//!    boundary instead of re-accepting older deliveries.
//!
//! Shared wire and error primitives live in [`cbor`] (canonical DAG-CBOR
//! value model, encoder, and strict decoder), [`cid`] (CIDv1 `dag-cbor`
//! `0x71` and `raw` `0x55` `sha2-256` handling), and [`error`] (the crate's
//! [`error::Error`] and [`error::Result`] types).
//!
//! Transport is injected throughout, so the crate does no network I/O
//! itself; the binary reads its CAR, PLC-log and DID-document inputs
//! from files the caller fetched, and its live frames from a frames
//! file the caller's websocket transport captured.
//!
//! Foundational primitives shared across the pipeline live in [`cbor`]
//! (canonical DAG-CBOR encoder and strict decoder), [`cid`] (CIDv1
//! handling for `dag-cbor` and `raw` codecs), [`did`] (AT Protocol DID
//! keys and documents), and [`error`] (crate [`Error`] and [`Result`]).

pub mod apply;
pub mod blobs;
pub mod car;
pub mod cbor;
pub mod cid;
pub mod did;
pub mod error;
pub mod live;
pub mod live_verify;
pub mod manifest;
pub mod mst;
pub mod pds;
pub mod plc;
pub mod repo;
pub mod resolve;
pub mod store_file;

pub use apply::{ApplyOutcome, ApplyReport, MemoryRecordStore, RecordStore, StoredRecord};
pub use blobs::{BlobFetchReport, BlobReference, BlobStore};
pub use cid::Cid;
pub use did::AtprotoKey;
pub use error::{Error, Result};
pub use live::{LiveEvent, LiveFollow, LiveFollowProgress, LiveReport};
pub use live_verify::{VerifiedCommit, verify_firehose_commit};
pub use manifest::ProvenanceManifest;
pub use repo::VerifiedRepo;
pub use resolve::ResolvedIdentity;
pub use store_file::FileRecordStore;
