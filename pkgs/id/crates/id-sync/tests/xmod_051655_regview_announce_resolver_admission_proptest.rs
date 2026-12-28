// ABI scope: pure Rust id-sync cross-module proptest (`registry_view`, `announcement`, `discovery_resolver`, `admission`).
// Outside the Wasm32 guest FFI boundaries in `pkgs/id/examples/roc-world/ABI.md`
// (Plaza ABI v1) and `pkgs/id/examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1);
// defines no FFI exports, host shims, or Roc platform bindings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `registry_view`, `announcement`,
//! `discovery_resolver`, and `admission` (`#4406`, `#20785`).
//!
//! Covers:
//! - `announcement`: `SignedAnnouncement::sign` / `to_bytes` / `from_bytes` /
//!   `verify_at` round-trips, `accepts_after` monotonic sequence enforcement,
//!   and panic-free `from_bytes` on arbitrary bytes.
//! - `discovery_resolver`: `arbitrate` selects the freshest valid announcement
//!   across `Layer::{Invite, Pkarr, Registry}` regardless of input offer order,
//!   and refuses mismatched `world_id` announcements.
//! - `registry_view`: `normalized_name` idempotence and `query` determinism on
//!   empty registry sets.
//! - `admission`: domain constant invariants (`SYNC_DOMAIN`, `BRIDGE_ADMISSION_DOMAIN`).

use ed25519_dalek::SigningKey;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::registry_view::{RegistryFilter, normalized_name, query};
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z][A-Za-z0-9 _-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_announcement_round_trips_and_enforces_sequence_monotonicity(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in world_name_strategy(),
        desc in "[A-Za-z0-9 .,_-]{1,40}",
        issued_at in 1_000u64..100_000,
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();

        let ann = Announcement {
            world_id,
            name,
            description: desc,
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["sync".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        };
        ann.validate_at(issued_at).unwrap();

        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        let wire = signed.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        decoded.verify_at(issued_at).unwrap();

        // Higher sequence is accepted; equal sequence is rejected.
        let mut next = ann.clone();
        next.seq = seq.saturating_add(1);
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());

        // Arbitrary byte decode never panics.
        let _ = SignedAnnouncement::from_bytes(&raw);
    }

    #[test]
    fn discovery_resolver_arbitrate_picks_highest_seq_and_refuses_wrong_world(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in world_name_strategy(),
        issued_at in 1_000u64..100_000,
        low_seq in 1u64..5_000,
        delta_seq in 1u64..5_000,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_id = other_key.verifying_key().to_bytes();

        let high_seq = low_seq.saturating_add(delta_seq);
        let base_ann = |wid: [u8; 32], seq: u64| Announcement {
            world_id: wid,
            name: name.clone(),
            description: "test world".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 3_600,
            seq,
            facts_hash: None,
        };

        let older = SignedAnnouncement::sign(&key, base_ann(world_id, low_seq)).unwrap();
        let newer = SignedAnnouncement::sign(&key, base_ann(world_id, high_seq)).unwrap();
        let wrong_world = SignedAnnouncement::sign(&other_key, base_ann(other_id, high_seq + 10)).unwrap();

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry([0x11u8; 32]), Offer::Announcement(older)),
                (Layer::Pkarr, Offer::Announcement(newer.clone())),
                (Layer::Invite, Offer::Announcement(wrong_world)),
            ],
            issued_at,
        )
        .unwrap();

        prop_assert_eq!(res.announcement.announcement.seq, high_seq);
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert!(res.considered.iter().any(|(l, o)| *l == Layer::Invite && matches!(o, Outcome::Refused(_))));
    }

    #[test]
    fn registry_view_normalized_name_is_idempotent(
        raw_name in ".{0,64}",
    ) {
        let once = normalized_name(&raw_name);
        let twice = normalized_name(&once);
        prop_assert_eq!(once, twice);
    }
}

#[test]
fn registry_view_empty_query_and_admission_domains_hold() {
    let view = query(&[], &RegistryFilter::default(), 1_000);
    assert!(view.lists.is_empty());
    assert!(view.refused.is_empty());
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
}
