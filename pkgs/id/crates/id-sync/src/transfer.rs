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

    let action = decide_conflict_action(existing, hash, dest_name, replace)?;
    match action {
        ConflictAction::AlreadyPresent => {
            return Ok(receipt_for(action, hash, source_name, dest_name, dest_id));
        }
        ConflictAction::Create => {
            // Bytes before name, confirmed before success: push_and_name
            // pushes the complete blob and returns only after the
            // destination's Put response confirms registration, so a failure
            // here leaves no visible name behind.
            push_and_name(store, endpoint, dest, dest_name, hash)
                .await
                .context("pushing the blob to the destination and registering its name")?;
        }
        ConflictAction::Replace => {
            // Bytes are confirmed before the server archives and installs this
            // exact hash. No ordinary filename is borrowed as staging, and there
            // is no cleanup that can delete another transfer's or user's file.
            push_and_replace(store, endpoint, dest, dest_name, hash)
                .await
                .context("pushing the blob and committing the hash-bound replacement")?;
        }
    }

    Ok(receipt_for(action, hash, source_name, dest_name, dest_id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConflictAction {
    AlreadyPresent,
    Create,
    Replace,
}

fn decide_conflict_action(
    existing: Option<Hash>,
    hash: Hash,
    dest_name: &str,
    replace: bool,
) -> Result<ConflictAction> {
    match existing {
        Some(existing_hash) if existing_hash == hash => Ok(ConflictAction::AlreadyPresent),
        Some(_) if !replace => bail!(
            "destination already has a different file named {dest_name:?}; \
             refusing to replace it (retry with replacement enabled to \
             archive the existing file and replace it)"
        ),
        Some(_) => Ok(ConflictAction::Replace),
        None => Ok(ConflictAction::Create),
    }
}

fn receipt_for(
    action: ConflictAction,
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
        already_present: matches!(action, ConflictAction::AlreadyPresent),
        replaced: matches!(action, ConflictAction::Replace),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use iroh_base::SecretKey;
    use proptest::prelude::*;

    fn hash_from(bytes: [u8; 32]) -> Hash {
        Hash::from_bytes(bytes)
    }

    fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
        SecretKey::from_bytes(&bytes).public()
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
            let action = decide_conflict_action(Some(hash), hash, &dest_name, replace)
                .expect("matching destination hash must succeed idempotently");
            prop_assert_eq!(action, ConflictAction::AlreadyPresent);

            let receipt = receipt_for(action, hash, &source_name, &dest_name, dest);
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
            let err = decide_conflict_action(Some(existing), target, &dest_name, false)
                .expect_err("conflicting hash without replace must be refused");
            let msg = err.to_string();
            prop_assert!(msg.contains(&format!("{dest_name:?}")));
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
            let action = decide_conflict_action(Some(existing), target, &dest_name, true)
                .expect("conflicting hash with replace=true must select Replace");
            prop_assert_eq!(action, ConflictAction::Replace);

            let receipt = receipt_for(action, target, &source_name, &dest_name, dest);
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
            let action = decide_conflict_action(None, target, &dest_name, replace)
                .expect("absent destination name must create cleanly");
            prop_assert_eq!(action, ConflictAction::Create);

            let receipt = receipt_for(action, target, &source_name, &dest_name, dest);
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
            if let Ok(action) = decide_conflict_action(existing, target, &dest_name, replace) {
                let receipt = receipt_for(action, target, &source_name, &dest_name, dest);
                prop_assert!(!(receipt.already_present && receipt.replaced));
            }
        }
    }

    #[test]
    fn boundary_hashes_all_zero_and_all_ff_are_distinct() {
        let zero = hash_from([0u8; 32]);
        let ff = hash_from([0xFFu8; 32]);
        assert!(decide_conflict_action(Some(zero), ff, "boundary.bin", false).is_err());
        assert_eq!(
            decide_conflict_action(Some(zero), ff, "boundary.bin", true).unwrap(),
            ConflictAction::Replace
        );
        assert_eq!(
            decide_conflict_action(Some(zero), zero, "boundary.bin", false).unwrap(),
            ConflictAction::AlreadyPresent
        );
    }
}
