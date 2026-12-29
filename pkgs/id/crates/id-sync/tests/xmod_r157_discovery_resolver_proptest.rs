//! Property-based audit suite for `id_sync::discovery_resolver` (Run 157, Refs #10708).
//!
//! Covers `Layer` ordering and display determinism, `arbitrate` offer-order invariance,
//! highest-`seq` selection with `Layer` tie-breaking, visibility enforcement on registry
//! layers, wrong-world/expired/non-announcement offer handling, `registry_offer` lookup,
//! and `search` / `search_filtered` deduplication, sorting, and filtering invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_signed_announcement(
    key: &SigningKey,
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    seq: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description,
        subject: Subject::Endpoint {
            node_id: [0x11; 32],
            relay: None,
        },
        occupancy,
        tags,
        visibility,
        issued_at: NOW.saturating_sub(60),
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err}")))
}

fn publish_registry(
    reg_seed: [u8; 32],
    entries: Vec<SignedAnnouncement>,
) -> Result<SignedRegistryList, TestCaseError> {
    let mut registry = Registry::new(key_from_seed(reg_seed), "audit-registry")
        .map_err(|err| TestCaseError::fail(format!("failed to create registry: {err}")))?;
    for entry in entries {
        registry
            .include(entry, NOW.saturating_sub(30))
            .map_err(|err| TestCaseError::fail(format!("failed to include entry: {err}")))?;
    }
    registry
        .publish(NOW.saturating_sub(10))
        .map_err(|err| TestCaseError::fail(format!("failed to publish registry: {err}")))
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::NearFull),
        Just(Occupancy::HasRoom),
        Just(Occupancy::Full),
    ]
}

fn arb_non_listed_visibility() -> impl Strategy<Value = Visibility> {
    Just(Visibility::Unlisted)
}

proptest! {
    #[test]
    fn layer_ordering_and_display_are_total_and_deterministic(
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
    ) {
        let la = Layer::Registry(reg_a);
        let lb = Layer::Registry(reg_b);

        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < la);
        prop_assert!(Layer::Pkarr < lb);
        prop_assert_eq!(la.cmp(&lb), reg_a.cmp(&reg_b));

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let disp_a = la.to_string();
        prop_assert!(disp_a.starts_with("registry "));
        prop_assert_eq!(disp_a, la.to_string());
    }

    #[test]
    fn arbitrate_is_permutation_invariant_and_breaks_ties_by_layer(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        seq_lo in 1_u64..=10_000_u64,
        delta in 1_u64..=10_000_u64,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_id = key_from_seed(reg_seed).verifying_key().to_bytes();
        let seq_hi = seq_lo + delta;

        let ann_lo = make_signed_announcement(
            &world_key,
            "Harbor".to_owned(),
            "quiet harbor".to_owned(),
            vec!["sailing".to_owned()],
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_lo,
            NOW + 3_600,
        )?;
        let ann_hi = make_signed_announcement(
            &world_key,
            "Harbor".to_owned(),
            "updated harbor".to_owned(),
            vec!["sailing".to_owned()],
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_hi,
            NOW + 3_600,
        )?;

        let forward = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(ann_lo.clone())),
                (Layer::Registry(reg_id), Offer::Announcement(ann_hi.clone())),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("forward arbitrate failed: {err}")))?;

        let reversed = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_id), Offer::Announcement(ann_hi.clone())),
                (Layer::Invite, Offer::Announcement(ann_lo.clone())),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("reversed arbitrate failed: {err}")))?;

        prop_assert_eq!(forward.layer, Layer::Registry(reg_id));
        prop_assert_eq!(forward.announcement.announcement.seq, seq_hi);
        prop_assert_eq!(forward.layer, reversed.layer);
        prop_assert_eq!(forward.announcement, reversed.announcement);
        prop_assert_eq!(&forward.considered, &reversed.considered);
        prop_assert!(forward.considered.contains(&(
            Layer::Invite,
            Outcome::Superseded { seq: seq_lo },
        )), "expected invite offer superseded at seq_lo");
        prop_assert!(forward.considered.contains(&(Layer::Registry(reg_id), Outcome::Chosen)));

        // Tie on seq must be won by the earlier Layer (Invite < Pkarr < Registry).
        let tied = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_id), Offer::Announcement(ann_hi.clone())),
                (Layer::Pkarr, Offer::Announcement(ann_hi.clone())),
                (Layer::Invite, Offer::Announcement(ann_hi)),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("tied arbitrate failed: {err}")))?;
        prop_assert_eq!(tied.layer, Layer::Invite);
        prop_assert_eq!(tied.considered.len(), 3);
        prop_assert_eq!(tied.considered[0].0, Layer::Invite);
        prop_assert_eq!(tied.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(tied.considered[2].0, Layer::Registry(reg_id));
    }

    #[test]
    fn arbitrate_refuses_non_listed_on_registry_but_accepts_on_direct_layers(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        vis in arb_non_listed_visibility(),
        seq in 1_u64..=10_000_u64,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_id = key_from_seed(reg_seed).verifying_key().to_bytes();

        let ann = make_signed_announcement(
            &world_key,
            "PrivateCove".to_owned(),
            "hidden cove".to_owned(),
            Vec::new(),
            Occupancy::NearFull,
            vis,
            seq,
            NOW + 3_600,
        )?;

        let reg_only = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_id), Offer::Announcement(ann.clone()))],
            NOW,
        );
        prop_assert!(reg_only.is_err());

        let with_pkarr = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_id), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann)),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("pkarr arbitrate failed: {err}")))?;
        prop_assert_eq!(with_pkarr.layer, Layer::Pkarr);
        prop_assert!(matches!(
            with_pkarr.considered.as_slice(),
            [
                (Layer::Pkarr, Outcome::Chosen),
                (Layer::Registry(_), Outcome::Refused(_)),
            ]
        ));
    }

    #[test]
    fn arbitrate_rejects_wrong_world_and_expired_and_preserves_non_announcement_outcomes(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        reason in "[a-z0-9 _-]{1,24}",
    ) {
        prop_assume!(world_seed != other_seed);
        prop_assume!(reg_a != reg_b);

        let world_key = key_from_seed(world_seed);
        let other_key = key_from_seed(other_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let wrong_world = make_signed_announcement(
            &other_key,
            "Other".to_owned(),
            "other world".to_owned(),
            Vec::new(),
            Occupancy::HasRoom,
            Visibility::Listed,
            1,
            NOW + 3_600,
        )?;
        prop_assert!(arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(wrong_world))],
            NOW,
        )
        .is_err());

        let expired = make_signed_announcement(
            &world_key,
            "Expired".to_owned(),
            "stale".to_owned(),
            Vec::new(),
            Occupancy::HasRoom,
            Visibility::Listed,
            2,
            NOW.saturating_sub(1),
        )?;
        prop_assert!(arbitrate(
            &world_id,
            vec![(Layer::Pkarr, Offer::Announcement(expired))],
            NOW,
        )
        .is_err());

        let valid = make_signed_announcement(
            &world_key,
            "Live".to_owned(),
            "fresh".to_owned(),
            Vec::new(),
            Occupancy::HasRoom,
            Visibility::Listed,
            3,
            NOW + 3_600,
        )?;
        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(valid)),
                (Layer::Pkarr, Offer::Absent),
                (Layer::Registry(reg_a), Offer::Delisted(reason.clone())),
                (Layer::Registry(reg_b), Offer::Failed(reason.clone())),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate with valid offer failed: {err}")))?;
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert!(res.considered.contains(&(Layer::Pkarr, Outcome::Absent)));
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_a), Outcome::Delisted(reason.clone()))));
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_b), Outcome::Failed(reason))));
    }

    #[test]
    fn registry_offer_and_search_deduplicate_sort_and_filter_consistently(
        world_seed_a in any::<[u8; 32]>(),
        world_seed_b in any::<[u8; 32]>(),
        reg_seed_1 in any::<[u8; 32]>(),
        reg_seed_2 in any::<[u8; 32]>(),
        seq_lo in 1_u64..=5_000_u64,
        delta in 1_u64..=5_000_u64,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        tag_token in "[a-z]{3,10}",
    ) {
        prop_assume!(world_seed_a != world_seed_b);
        prop_assume!(reg_seed_1 != reg_seed_2);

        let key_a = key_from_seed(world_seed_a);
        let key_b = key_from_seed(world_seed_b);
        let wid_a = key_a.verifying_key().to_bytes();
        let wid_b = key_b.verifying_key().to_bytes();
        let seq_hi = seq_lo + delta;

        let ann_a_old = make_signed_announcement(
            &key_a,
            "Alpha".to_owned(),
            "first copy".to_owned(),
            vec![tag_token.clone()],
            occ_a,
            Visibility::Listed,
            seq_lo,
            NOW + 3_600,
        )?;
        let ann_a_new = make_signed_announcement(
            &key_a,
            "Alpha".to_owned(),
            "newer copy".to_owned(),
            vec![tag_token.clone()],
            occ_a,
            Visibility::Listed,
            seq_hi,
            NOW + 3_600,
        )?;
        let ann_b = make_signed_announcement(
            &key_b,
            "Beta".to_owned(),
            "second world".to_owned(),
            vec!["other".to_owned()],
            occ_b,
            Visibility::Listed,
            seq_lo,
            NOW + 3_600,
        )?;

        let list1 = publish_registry(reg_seed_1, vec![ann_a_old, ann_b])?;
        let list2 = publish_registry(reg_seed_2, vec![ann_a_new])?;

        match registry_offer(&list2, &wid_a) {
            Offer::Announcement(found) => {
                prop_assert_eq!(found.announcement.world_id, wid_a);
                prop_assert_eq!(found.announcement.seq, seq_hi);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Offer::Announcement for present world, got {other:?}"
                )));
            }
        }
        prop_assert!(matches!(registry_offer(&list2, &wid_b), Offer::Absent));

        let lists = vec![list1, list2];
        let all_unfiltered = search(&lists, "", NOW);
        let all_via_filtered = search_filtered(&lists, "", None, NOW);
        prop_assert_eq!(all_unfiltered.len(), 2);
        prop_assert_eq!(all_unfiltered.len(), all_via_filtered.len());

        // Sorted by (name, world_id): "Alpha" before "Beta", and "Alpha" deduplicated to seq_hi.
        prop_assert_eq!(all_unfiltered[0].announcement.announcement.world_id, wid_a);
        prop_assert_eq!(all_unfiltered[0].announcement.announcement.seq, seq_hi);
        prop_assert_eq!(all_unfiltered[1].announcement.announcement.world_id, wid_b);

        // Case-insensitive tag match with surrounding whitespace.
        let upper_query = format!("  {}  ", tag_token.to_uppercase());
        let tag_hits = search(&lists, &upper_query, NOW);
        prop_assert!(tag_hits.iter().any(|e| e.announcement.announcement.world_id == wid_a));

        // Occupancy filtering must return only entries matching the requested occupancy.
        let filtered_occ = search_filtered(&lists, "", Some(occ_a), NOW);
        prop_assert!(filtered_occ
            .iter()
            .all(|e| e.announcement.announcement.occupancy == occ_a));
        prop_assert!(filtered_occ
            .iter()
            .any(|e| e.announcement.announcement.world_id == wid_a));
    }
}
