//! Cross-module property-based tests for `id_sync::discovery_resolver` and
//! `id_sync::discovery_client`.
//!
//! Covers `ClientDiscoveryConfig` subscription set semantics, visibility
//! publishability/listability predicates, and `arbitrate` permutation
//! invariance, highest-seq selection, layer-order tie-breaking, and registry
//! unlisted/expiry/world-id refusal rules.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn signed_announcement(
    key: &SigningKey,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
    visibility: Visibility,
) -> SignedAnnouncement {
    let world_id = key.verifying_key().to_bytes();
    let bounded_lifetime = lifetime.clamp(1, MAX_LIFETIME_SECONDS);
    let expires_at = issued_at.saturating_add(bounded_lifetime);
    let announcement = Announcement {
        world_id,
        name: format!("world-{seq}"),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, announcement).expect("valid announcement signs")
}

proptest! {
    #[test]
    fn client_discovery_config_subscription_and_visibility_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=12),
        curated in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
    ) {
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        for vis in [None, Some(Visibility::Unlisted), Some(Visibility::Listed)] {
            if registry_listable(vis) {
                prop_assert!(pkarr_publishable(vis));
            }
        }
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        for key in &keys {
            cfg.subscribe(*key);
            cfg.subscribe(*key);
            prop_assert!(cfg.is_subscribed(key));
        }

        // No duplicate keys are ever retained.
        let unique_count = cfg
            .subscribed_registries
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        prop_assert_eq!(unique_count, cfg.subscribed_registries.len());

        for key in &keys {
            cfg.unsubscribe(key);
            prop_assert!(!cfg.is_subscribed(key));
        }
        prop_assert!(cfg.subscribed_registries.is_empty());

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert_eq!(&hosted.subscribed_registries, &vec![curated]);
        prop_assert!(hosted.is_subscribed(&curated));
    }

    #[test]
    fn arbitrate_is_permutation_invariant_and_selects_highest_seq_then_earliest_layer(
        secret in any::<[u8; 32]>(),
        reg_key_a in any::<[u8; 32]>(),
        reg_key_b in any::<[u8; 32]>(),
        seq_invite in 0u64..=10_000,
        seq_pkarr in 0u64..=10_000,
        seq_reg_a in 0u64..=10_000,
        seq_reg_b in 0u64..=10_000,
        issued_at in 1_000u64..=1_000_000_000,
    ) {
        prop_assume!(reg_key_a != reg_key_b);
        let key = SigningKey::from_bytes(&secret);
        let world_id = key.verifying_key().to_bytes();
        let now = issued_at + 10;

        let offers_forward = vec![
            (Layer::Invite, Offer::Announcement(signed_announcement(&key, seq_invite, issued_at, 3600, Visibility::Listed))),
            (Layer::Pkarr, Offer::Announcement(signed_announcement(&key, seq_pkarr, issued_at, 3600, Visibility::Listed))),
            (Layer::Registry(reg_key_a), Offer::Announcement(signed_announcement(&key, seq_reg_a, issued_at, 3600, Visibility::Listed))),
            (Layer::Registry(reg_key_b), Offer::Announcement(signed_announcement(&key, seq_reg_b, issued_at, 3600, Visibility::Listed))),
        ];
        let mut offers_reversed = offers_forward.clone();
        offers_reversed.reverse();

        let res_fwd = arbitrate(&world_id, offers_forward, now).expect("valid offers arbitrate");
        let res_rev = arbitrate(&world_id, offers_reversed, now).expect("reversed offers arbitrate");

        prop_assert_eq!(&res_fwd, &res_rev);

        let max_seq = [seq_invite, seq_pkarr, seq_reg_a, seq_reg_b]
            .into_iter()
            .max()
            .unwrap_or(0);
        prop_assert_eq!(res_fwd.announcement.announcement.seq, max_seq);

        let chosen_count = res_fwd
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        // On equal seq, the layer earlier in Layer::Ord must win.
        for (layer, outcome) in &res_fwd.considered {
            if let Outcome::Superseded { seq } = outcome {
                prop_assert!(*seq <= max_seq);
                if *seq == max_seq {
                    prop_assert!(*layer > res_fwd.layer);
                }
            }
        }
    }

    #[test]
    fn arbitrate_refuses_unlisted_registry_expired_and_wrong_world_offers(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        issued_at in 1_000u64..=1_000_000_000,
    ) {
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);
        let world_a = key_a.verifying_key().to_bytes();
        let world_b = key_b.verifying_key().to_bytes();
        prop_assume!(world_a != world_b);

        // Unlisted announcement served by a registry must be refused.
        let unlisted = signed_announcement(&key_a, seq, issued_at, 3600, Visibility::Unlisted);
        let err_unlisted = arbitrate(
            &world_a,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted.clone()))],
            issued_at + 10,
        );
        prop_assert!(err_unlisted.is_err());

        // Same unlisted announcement on Invite or Pkarr is accepted.
        let ok_pkarr = arbitrate(
            &world_a,
            vec![(Layer::Pkarr, Offer::Announcement(unlisted))],
            issued_at + 10,
        );
        prop_assert!(ok_pkarr.is_ok());

        // Expired announcement is refused everywhere.
        let listed = signed_announcement(&key_a, seq, issued_at, 60, Visibility::Listed);
        let expired_now = listed.announcement.expires_at.saturating_add(1);
        prop_assert!(
            arbitrate(
                &world_a,
                vec![(Layer::Invite, Offer::Announcement(listed))],
                expired_now,
            )
            .is_err()
        );

        // Wrong world_id announcement is refused.
        let wrong_world = signed_announcement(&key_b, seq, issued_at, 3600, Visibility::Listed);
        prop_assert!(
            arbitrate(
                &world_a,
                vec![(Layer::Invite, Offer::Announcement(wrong_world))],
                issued_at + 10,
            )
            .is_err()
        );
    }
}
