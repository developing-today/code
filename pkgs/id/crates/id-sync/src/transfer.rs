//! Server-to-server file transfer (#5345; design #4975).
//!
//! A user-initiated, single-file *copy* from one running `id` server to
//! another. The source server performs the transfer with its own identity:
//! it looks the name up in its store, pushes the blob to the destination
//! over the existing blobs protocol (`BLOBS_ALPN`), and only then registers
//! the destination name over the meta protocol (`/iroh-meta/3`). The
//! destination's existing write policy therefore sees the authenticated
//! *source-server* node ID — never the initiating CLI's client key — and
//! the destination records that node as the copy's `origin` with its own
//! first-write time as `created` (#4973/#5191 listing contract).
//!
//! Contract (from #5345 and the #4975 decision):
//!
//! - Bytes before name: the complete blob is pushed and confirmed before
//!   the destination name is registered, so an interrupted send never
//!   leaves a visible dangling name.
//! - The source is never modified or deleted; a send is a copy.
//! - Repeating the same transfer is idempotent: if the destination name
//!   already points at the same hash, the send reports
//!   [`TransferReceipt::already_present`] without pushing anything.
//! - Name conflicts refuse by default. Replacement must be explicit
//!   (`replace`); a hash-bound server request registers the new content
//!   directly and preserves the replaced file under
//!   the file store's canonical `<name>.archive.<unix-ts>` archive name.
//! - No new transport channel: bytes ride `BLOBS_ALPN`, control and
//!   registration ride `/iroh-meta/3`, exactly like `id put` to a remote
//!   node ([`crate::meta_client::push_and_name`] does the push+register
//!   ordering); this module adds the conflict policy and the receipt.
//!
//! The one known race is the same one the rest of the meta protocol
//! accepts: the conflict pre-check and the final registration are separate
//! requests, so a third party writing the same destination name in
//! between can still be overwritten by the registration. The pre-check
//! exists so the *ordinary* conflict — the name was taken long before the
//! send started — is refused before any bytes move.

use anyhow::{Context, Result, bail};
use iroh::{EndpointAddr, endpoint::Endpoint};
use iroh_base::EndpointId;
use iroh_blobs::{Hash, api::Store};

use crate::meta_client::{expect_ok, request_over};
use crate::meta_client::{push_and_name, push_and_replace};
use crate::protocol::META_ALPN;
use crate::protocol::{MetaRequest, MetaResponse};

/// Mutually exclusive outcome of a server-to-server file transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferOutcome {
    /// Destination did not have `dest_name`; bytes were pushed and registered.
    Copied,
    /// Destination already had `dest_name` pointing at the same hash; no bytes moved.
    AlreadyPresent,
    /// Destination had different content at `dest_name` which was archived and replaced.
    Replaced,
}

impl TransferOutcome {
    /// Stable lowercase metric/log label for this transfer outcome.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Copied => "copied",
            Self::AlreadyPresent => "already_present",
            Self::Replaced => "replaced",
        }
    }
}

/// What a completed (or already-completed) transfer did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferReceipt {
    /// Content hash that was transferred.
    pub hash: Hash,
    /// Name of the file on the source server.
    pub source_name: String,
    /// Name registered on the destination.
    pub dest_name: String,
    /// Destination node ID.
    pub dest: EndpointId,
    /// The destination already had `dest_name` pointing at `hash`; nothing
    /// was pushed. This is what makes a retry of the same send safe.
    pub already_present: bool,
    /// An existing, different file at `dest_name` was archived and replaced
    /// (only possible when the send opted into replacement).
    pub replaced: bool,
}

impl TransferReceipt {
    /// Classify the transfer into a single mutually exclusive [`TransferOutcome`].
    #[must_use]
    pub const fn outcome(&self) -> TransferOutcome {
        if self.already_present {
            TransferOutcome::AlreadyPresent
        } else if self.replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        }
    }

    /// Return `true` when blob bytes were pushed to the destination.
    #[must_use]
    pub const fn pushed_bytes(&self) -> bool {
        !self.already_present
    }

    /// Return `true` when the destination was registered under a different name
    /// than `source_name`.
    #[must_use]
    pub fn is_renamed(&self) -> bool {
        self.source_name != self.dest_name
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransferDecision {
    AlreadyPresent,
    PutNew,
    ReplaceExisting,
}

fn classify_conflict(
    existing: Option<Hash>,
    target: Hash,
    dest_name: &str,
    replace: bool,
) -> Result<TransferDecision> {
    match existing {
        Some(existing_hash) if existing_hash == target => Ok(TransferDecision::AlreadyPresent),
        Some(_) if !replace => {
            bail!(
                "destination already has a different file named {dest_name:?};                  refusing to replace it (retry with replacement enabled to                  archive the existing file and replace it)"
            );
        }
        Some(_) => Ok(TransferDecision::ReplaceExisting),
        None => Ok(TransferDecision::PutNew),
    }
}

/// Copy `hash` from this node's `store` to the destination node at `dest`,
/// registering it there as `dest_name`.
///
/// `endpoint` must carry the *source server's* identity: the destination
/// authorizes the push and the registration against that node ID, and
/// records it as the copy's origin.
///
/// Refuses (before pushing any bytes) when `dest_name` already names
/// different content on the destination and `replace` is false.
pub async fn send_file(
    store: &Store,
    endpoint: &Endpoint,
    dest: EndpointAddr,
    source_name: &str,
    hash: Hash,
    dest_name: &str,
    replace: bool,
) -> Result<TransferReceipt> {
    let dest_id = dest.id;

    // Conflict pre-check on a short-lived meta connection, before any
    // bytes move: an ordinary conflict must not cost a full blob push,
    // and a refused send must leave the destination untouched.
    let meta_conn = id_core::connectivity::connect(endpoint, dest.clone(), META_ALPN)
        .await
        .context("connecting to the destination for the conflict pre-check")?;
    let existing = match expect_ok(
        request_over(
            &meta_conn,
            &MetaRequest::Get {
                filename: dest_name.to_owned(),
            },
        )
        .await?,
    )? {
        MetaResponse::Get { hash } => hash,
        _ => bail!("unexpected response to destination name lookup"),
    };
    meta_conn.close(0u32.into(), b"done");

    let replaced = match classify_conflict(existing, hash, dest_name, replace)? {
        TransferDecision::AlreadyPresent => {
            return Ok(TransferReceipt {
                hash,
                source_name: source_name.to_owned(),
                dest_name: dest_name.to_owned(),
                dest: dest_id,
                already_present: true,
                replaced: false,
            });
        }
        TransferDecision::ReplaceExisting => true,
        TransferDecision::PutNew => false,
    };

    if !replaced {
        // Bytes before name, confirmed before success: push_and_name
        // pushes the complete blob and returns only after the
        // destination's Put response confirms registration, so a failure
        // here leaves no visible name behind.
        push_and_name(store, endpoint, dest, dest_name, hash)
            .await
            .context("pushing the blob to the destination and registering its name")?;
    } else {
        // Bytes are confirmed before the server archives and installs this
        // exact hash. No ordinary filename is borrowed as staging, and there
        // is no cleanup that can delete another transfer's or user's file.
        push_and_replace(store, endpoint, dest, dest_name, hash)
            .await
            .context("pushing the blob and committing the hash-bound replacement")?;
    }

    Ok(TransferReceipt {
        hash,
        source_name: source_name.to_owned(),
        dest_name: dest_name.to_owned(),
        dest: dest_id,
        already_present: false,
        replaced,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn classify_conflict_enforces_idempotency_and_replace_policy() {
        let h1 = Hash::new(b"alpha");
        let h2 = Hash::new(b"beta");

        assert_eq!(
            classify_conflict(None, h1, "doc.txt", false).unwrap(),
            TransferDecision::PutNew
        );
        assert_eq!(
            classify_conflict(Some(h1), h1, "doc.txt", false).unwrap(),
            TransferDecision::AlreadyPresent
        );
        assert!(classify_conflict(Some(h2), h1, "doc.txt", false).is_err());
        assert_eq!(
            classify_conflict(Some(h2), h1, "doc.txt", true).unwrap(),
            TransferDecision::ReplaceExisting
        );
    }

    #[test]
    fn receipt_helpers_classify_outcome_and_rename() {
        let dest = iroh_base::SecretKey::from_bytes(&[7_u8; 32]).public();
        let hash = Hash::new(b"payload");

        let copied = TransferReceipt {
            hash,
            source_name: "a.txt".to_owned(),
            dest_name: "a.txt".to_owned(),
            dest,
            already_present: false,
            replaced: false,
        };
        assert_eq!(copied.outcome(), TransferOutcome::Copied);
        assert_eq!(copied.outcome().as_str(), "copied");
        assert!(copied.pushed_bytes());
        assert!(!copied.is_renamed());

        let present = TransferReceipt {
            already_present: true,
            ..copied.clone()
        };
        assert_eq!(present.outcome(), TransferOutcome::AlreadyPresent);
        assert_eq!(present.outcome().as_str(), "already_present");
        assert!(!present.pushed_bytes());

        let replaced = TransferReceipt {
            dest_name: "b.txt".to_owned(),
            replaced: true,
            ..copied
        };
        assert_eq!(replaced.outcome(), TransferOutcome::Replaced);
        assert_eq!(replaced.outcome().as_str(), "replaced");
        assert!(replaced.pushed_bytes());
        assert!(replaced.is_renamed());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use iroh_base::SecretKey;
    use proptest::prelude::*;

    fn hash_from(bytes: [u8; 32]) -> Hash {
        Hash::from_bytes(bytes)
    }

    fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
        SecretKey::from_bytes(&bytes).public()
    }

    fn receipt_for(
        decision: TransferDecision,
        hash: Hash,
        source_name: &str,
        dest_name: &str,
        dest: EndpointId,
    ) -> TransferReceipt {
        TransferReceipt {
            hash,
            source_name: source_name.to_owned(),
            dest_name: dest_name.to_owned(),
            dest,
            already_present: matches!(decision, TransferDecision::AlreadyPresent),
            replaced: matches!(decision, TransferDecision::ReplaceExisting),
        }
    }

    proptest! {
        #[test]
        fn same_hash_is_always_idempotent_regardless_of_replace(
            hash_bytes in any::<[u8; 32]>(),
            dest_bytes in any::<[u8; 32]>(),
            source_name in ".*",
            dest_name in ".*",
            replace in any::<bool>(),
        ) {
            let hash = hash_from(hash_bytes);
            let dest = endpoint_from(dest_bytes);
            let decision = classify_conflict(Some(hash), hash, &dest_name, replace)
                .expect("matching destination hash must succeed idempotently");
            prop_assert_eq!(decision, TransferDecision::AlreadyPresent);

            let receipt = receipt_for(decision, hash, &source_name, &dest_name, dest);
            prop_assert!(receipt.already_present);
            prop_assert!(!receipt.replaced);
            prop_assert_eq!(receipt.hash, hash);
            prop_assert_eq!(receipt.source_name, source_name);
            prop_assert_eq!(receipt.dest_name, dest_name);
            prop_assert_eq!(receipt.dest, dest);
        }

        #[test]
        fn different_hash_without_replace_always_refuses_naming_dest(
            existing_bytes in any::<[u8; 32]>(),
            target_bytes in any::<[u8; 32]>(),
            dest_name in ".*",
        ) {
            prop_assume!(existing_bytes != target_bytes);
            let existing = hash_from(existing_bytes);
            let target = hash_from(target_bytes);
            let err = classify_conflict(Some(existing), target, &dest_name, false)
                .expect_err("conflicting hash without replace must be refused");
            let msg = err.to_string();
            let dest_debug = format!("{dest_name:?}");
            prop_assert!(msg.contains(&dest_debug));
            prop_assert!(msg.contains("refusing to replace it"));
        }

        #[test]
        fn different_hash_with_replace_selects_replacement(
            existing_bytes in any::<[u8; 32]>(),
            target_bytes in any::<[u8; 32]>(),
            dest_bytes in any::<[u8; 32]>(),
            source_name in ".*",
            dest_name in ".*",
        ) {
            prop_assume!(existing_bytes != target_bytes);
            let existing = hash_from(existing_bytes);
            let target = hash_from(target_bytes);
            let dest = endpoint_from(dest_bytes);
            let decision = classify_conflict(Some(existing), target, &dest_name, true)
                .expect("conflicting hash with replace=true must select ReplaceExisting");
            prop_assert_eq!(decision, TransferDecision::ReplaceExisting);

            let receipt = receipt_for(decision, target, &source_name, &dest_name, dest);
            prop_assert!(!receipt.already_present);
            prop_assert!(receipt.replaced);
            prop_assert_eq!(receipt.hash, target);
            prop_assert_eq!(receipt.source_name, source_name);
            prop_assert_eq!(receipt.dest_name, dest_name);
            prop_assert_eq!(receipt.dest, dest);
        }

        #[test]
        fn absent_destination_always_creates_never_marks_replaced(
            target_bytes in any::<[u8; 32]>(),
            dest_bytes in any::<[u8; 32]>(),
            source_name in ".*",
            dest_name in ".*",
            replace in any::<bool>(),
        ) {
            let target = hash_from(target_bytes);
            let dest = endpoint_from(dest_bytes);
            let decision = classify_conflict(None, target, &dest_name, replace)
                .expect("absent destination name must create cleanly");
            prop_assert_eq!(decision, TransferDecision::PutNew);

            let receipt = receipt_for(decision, target, &source_name, &dest_name, dest);
            prop_assert!(!receipt.already_present);
            prop_assert!(!receipt.replaced);
            prop_assert_eq!(receipt.hash, target);
            prop_assert_eq!(receipt.source_name, source_name);
            prop_assert_eq!(receipt.dest_name, dest_name);
            prop_assert_eq!(receipt.dest, dest);
        }

        #[test]
        fn receipt_flags_are_mutually_exclusive_across_all_inputs(
            existing_opt in prop::option::of(any::<[u8; 32]>()),
            target_bytes in any::<[u8; 32]>(),
            dest_bytes in any::<[u8; 32]>(),
            source_name in ".*",
            dest_name in ".*",
            replace in any::<bool>(),
        ) {
            let existing = existing_opt.map(hash_from);
            let target = hash_from(target_bytes);
            let dest = endpoint_from(dest_bytes);
            if let Ok(decision) = classify_conflict(existing, target, &dest_name, replace) {
                let receipt = receipt_for(decision, target, &source_name, &dest_name, dest);
                prop_assert!(!(receipt.already_present && receipt.replaced));
            }
        }
    }

    #[test]
    fn boundary_hashes_all_zero_and_all_ff_are_distinct() {
        let zero = hash_from([0u8; 32]);
        let ff = hash_from([0xFFu8; 32]);
        assert!(classify_conflict(Some(zero), ff, "boundary.bin", false).is_err());
        assert_eq!(
            classify_conflict(Some(zero), ff, "boundary.bin", true).unwrap(),
            TransferDecision::ReplaceExisting
        );
        assert_eq!(
            classify_conflict(Some(zero), zero, "boundary.bin", false).unwrap(),
            TransferDecision::AlreadyPresent
        );
    }
}
