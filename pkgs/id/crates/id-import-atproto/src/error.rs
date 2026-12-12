//! Error type for the AT Protocol importer slice.

use thiserror::Error;

/// Errors returned by every fallible operation in this crate.
#[derive(Debug, Error)]
pub enum Error {
    /// A CID string or byte form could not be parsed, or names a codec /
    /// hash this slice does not work with.
    #[error("invalid CID: {0}")]
    InvalidCid(String),
    /// CBOR bytes could not be decoded.
    #[error("CBOR decode error at offset {offset}: {message}")]
    Cbor {
        /// Byte offset at which decoding failed.
        offset: usize,
        /// What was wrong with the input.
        message: String,
    },
    /// A value cannot be represented in canonical DAG-CBOR (the encoding
    /// atproto hashes and signs), or decoded bytes were not canonical.
    #[error("canonical DAG-CBOR violation: {0}")]
    NonCanonical(String),
    /// A DID, did:key, or handle string was malformed, or names a key type
    /// this slice does not verify.
    #[error("invalid DID or key: {0}")]
    InvalidDid(String),
    /// A fetched DID document's `id` does not match the DID being resolved.
    #[error("DID document mismatch: expected {expected}, document says {found}")]
    DidMismatch {
        /// The DID that was asked for.
        expected: String,
        /// The `id` the document actually carries.
        found: String,
    },
    /// A signature did not verify against the expected key.
    #[error("signature verification failed: {0}")]
    Signature(String),
    /// The did:plc audit log chain is broken (bad `prev` link, bad entry
    /// CID, or a signature that does not chain to the prior rotation keys).
    #[error("PLC audit log chain broken at entry {index}: {message}")]
    PlcChain {
        /// Index of the offending log entry.
        index: usize,
        /// What was wrong with the entry.
        message: String,
    },
    /// CAR v1 bytes could not be read.
    #[error("CAR error: {0}")]
    Car(String),
    /// An MST node or the tree walk was inconsistent.
    #[error("MST error: {0}")]
    Mst(String),
    /// A repo commit object was malformed or failed a commit-level check.
    #[error("commit error: {0}")]
    Commit(String),
    /// A newly ingested commit's `rev` does not strictly follow the
    /// previously ingested `rev` for the same repo.
    #[error("rev regression: previous rev {prev}, new rev {new}")]
    RevRegression {
        /// The previously ingested revision.
        prev: String,
        /// The revision that failed to follow it.
        new: String,
    },
    /// The injected transport failed to fetch a URL.
    #[error("fetch failed for {url}: {message}")]
    Fetch {
        /// The URL that was being fetched.
        url: String,
        /// What the transport reported.
        message: String,
    },
    /// Handle resolution did not verify bidirectionally against the DID
    /// document.
    #[error("handle verification failed: {0}")]
    Handle(String),
    /// A required field (repo signing key, PDS endpoint, record block, …)
    /// was absent.
    #[error("missing data: {0}")]
    Missing(String),
    /// JSON (DID documents, PLC log, XRPC responses) could not be parsed.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Applying a verified ingest into a record store failed (slice 2):
    /// the store boundary reported a backend failure, or the caller's
    /// previous manifest does not belong to the DID being applied.
    #[error("store error: {0}")]
    Store(String),
    /// A blob fetch or blob store operation failed (slice 4): fetched
    /// bytes that do not hash to the CID that referenced them, or a
    /// blob backend failure.
    #[error("blob error: {0}")]
    Blob(String),
    /// A live-follow event (slice 5) was malformed or could not be
    /// applied: a `tooBig` commit, a create/update op missing its
    /// record or CID, record bytes that do not hash to the op's CID,
    /// or a relay sequence regression.
    #[error("live follow error: {0}")]
    Live(String),
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, Error>;
