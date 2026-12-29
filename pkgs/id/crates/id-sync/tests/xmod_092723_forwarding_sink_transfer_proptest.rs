//! Property-based tests for `id_sync::forwarding_sink` and `id_sync::transfer`.
//!
//! Run ID: `20261223-092723` (Rank 3 slice `forwarding_sink_transfer`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::{DropLocal, LocalSink, NextPeers};
use id_sync::transfer::TransferReceipt;
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::EndpointId;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn endpoint_id_from_seed(seed: [u8; 32]) -> EndpointId {
    let key = SigningKey::from_bytes(&seed);
    EndpointId::from_bytes(&key.verifying_key().to_bytes()).unwrap()
}

proptest! {
    #[test]
    fn next_peers_vec_preserves_order_ids_and_addresses(
        entries in prop::collection::vec(("[a-z0-9_-]{1,20}", any::<[u8; 32]>()), 0..=16),
    ) {
        let peers: Vec<(String, EndpointAddr)> = entries
            .iter()
            .map(|(relay_id, seed)| {
                let id = endpoint_id_from_seed(*seed);
                let addr = EndpointAddr::from_parts(id, std::iter::empty::<TransportAddr>());
                (relay_id.clone(), addr)
            })
            .collect();

        let returned = peers.next_peers();
        prop_assert_eq!(returned.len(), peers.len());
        for ((orig_id, orig_addr), (got_id, got_addr)) in peers.iter().zip(returned.iter()) {
            prop_assert_eq!(orig_id, got_id);
            prop_assert_eq!(orig_addr.id, got_addr.id);
        }
    }

    #[test]
    fn drop_local_accepts_any_signed_relayed_message_without_panicking(
        seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        created_at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            epoch,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            created_at,
        ).map_err(|err| TestCaseError::fail(format!("envelope sign failed: {err}")))?;

        let msg = RelayedMessage::new(env);
        let sink = DropLocal;
        sink.deliver(&msg);
        prop_assert!(msg.verify_envelope().is_ok());
    }

    #[test]
    fn transfer_receipt_preserves_fields_and_equality_semantics(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,32}",
        dest_name in "[a-zA-Z0-9._/-]{1,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        // An already-present idempotent transfer never reports replacement simultaneously.
        let effective_replaced = !already_present && replaced;
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_id_from_seed(dest_seed),
            already_present,
            replaced: effective_replaced,
        };

        let cloned = receipt.clone();
        prop_assert_eq!(cloned.clone(), receipt);
        prop_assert_eq!(cloned.source_name, source_name);
        prop_assert_eq!(cloned.dest_name, dest_name);
        prop_assert!(!(cloned.already_present && cloned.replaced));
    }
}
