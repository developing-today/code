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

impl Error {
    /// Returns a stable, snake_case machine-readable error code for cross-platform
    /// diagnostics, telemetry, and FFI boundary mapping.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidCid(_) => "invalid_cid",
            Self::Cbor { .. } => "cbor",
            Self::NonCanonical(_) => "non_canonical",
            Self::InvalidDid(_) => "invalid_did",
            Self::DidMismatch { .. } => "did_mismatch",
            Self::Signature(_) => "signature",
            Self::PlcChain { .. } => "plc_chain",
            Self::Car(_) => "car",
            Self::Mst(_) => "mst",
            Self::Commit(_) => "commit",
            Self::RevRegression { .. } => "rev_regression",
            Self::Fetch { .. } => "fetch",
            Self::Handle(_) => "handle",
            Self::Missing(_) => "missing",
            Self::Json(_) => "json",
            Self::Store(_) => "store",
            Self::Blob(_) => "blob",
            Self::Live(_) => "live",
        }
    }

    /// Returns `true` for errors originating from network transport or local
    /// record/blob storage backends (often candidates for retry).
    #[must_use]
    pub const fn is_transport_or_storage(&self) -> bool {
        matches!(self, Self::Fetch { .. } | Self::Store(_) | Self::Blob(_))
    }

    /// Returns `true` for cryptographic, canonical-encoding, DID-identity,
    /// audit-chain, or revision-monotonicity integrity failures.
    #[must_use]
    pub const fn is_integrity_failure(&self) -> bool {
        matches!(
            self,
            Self::NonCanonical(_)
                | Self::DidMismatch { .. }
                | Self::Signature(_)
                | Self::PlcChain { .. }
                | Self::RevRegression { .. }
        )
    }

    /// Returns `true` for wire-format or structural decoding failures
    /// (CID, CBOR, CAR, MST, or JSON parsing).
    #[must_use]
    pub const fn is_decode_failure(&self) -> bool {
        matches!(
            self,
            Self::InvalidCid(_)
                | Self::Cbor { .. }
                | Self::Car(_)
                | Self::Mst(_)
                | Self::Json(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_and_categories_cover_variants() {
        let fetch_err = Error::Fetch {
            url: "https://pds.example.com".to_string(),
            message: "timeout".to_string(),
        };
        assert_eq!(fetch_err.code(), "fetch");
        assert!(fetch_err.is_transport_or_storage());
        assert!(!fetch_err.is_integrity_failure());
        assert!(!fetch_err.is_decode_failure());

        let sig_err = Error::Signature("bad sig".to_string());
        assert_eq!(sig_err.code(), "signature");
        assert!(sig_err.is_integrity_failure());
        assert!(!sig_err.is_transport_or_storage());
        assert!(!sig_err.is_decode_failure());

        let rev_err = Error::RevRegression {
            prev: "b".to_string(),
            new: "a".to_string(),
        };
        assert_eq!(rev_err.code(), "rev_regression");
        assert!(rev_err.is_integrity_failure());

        let cbor_err = Error::Cbor {
            offset: 12,
            message: "truncated".to_string(),
        };
        assert_eq!(cbor_err.code(), "cbor");
        assert!(cbor_err.is_decode_failure());
        assert!(!cbor_err.is_integrity_failure());

        let live_err = Error::Live("tooBig".to_string());
        assert_eq!(live_err.code(), "live");
        assert!(!live_err.is_transport_or_storage());
        assert!(!live_err.is_integrity_failure());
        assert!(!live_err.is_decode_failure());

        let cases: &[(Error, &str)] = &[
            (Error::InvalidCid("x".to_string()), "invalid_cid"),
            (Error::NonCanonical("x".to_string()), "non_canonical"),
            (Error::InvalidDid("x".to_string()), "invalid_did"),
            (
                Error::DidMismatch {
                    expected: "a".to_string(),
                    found: "b".to_string(),
                },
                "did_mismatch",
            ),
            (
                Error::PlcChain {
                    index: 0,
                    message: "bad".to_string(),
                },
                "plc_chain",
            ),
            (Error::Car("x".to_string()), "car"),
            (Error::Mst("x".to_string()), "mst"),
            (Error::Commit("x".to_string()), "commit"),
            (Error::Handle("x".to_string()), "handle"),
            (Error::Missing("x".to_string()), "missing"),
            (Error::Store("x".to_string()), "store"),
            (Error::Blob("x".to_string()), "blob"),
        ];
        for (err, expected_code) in cases {
            assert_eq!(err.code(), *expected_code);
        }

        if let Err(json_err) = serde_json::from_str::<serde_json::Value>("{") {
            let err = Error::from(json_err);
            assert_eq!(err.code(), "json");
            assert!(err.is_decode_failure());
        } else {
            assert!(false, "expected malformed JSON to fail parsing");
        }
    }
}
