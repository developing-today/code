//! Property-based invariants for `id_sync::discovery_resolver` (#10708, #6287).
//!
//! Covers:
//! - `Layer` total ordering (`Invite < Pkarr < Registry(k)`) and `Display` formatting.
//! - `arbitrate` permutation invariance, highest-`seq` selection, and layer tie-breaking.
//! - `arbitrate` refusal of unlisted registry offers, foreign `world_id`, modified signatures,
//!   and expired announcements, plus non-veto preservation of `Absent`/`Delisted`/`Failed`.
//! - `search`, `search_filtered`, `registry_offer`, and `Resolver::new` / `registries`
//!   deduplication, ordering, occupancy filtering, and ASCII case/whitespace folding.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, Resolver, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_announcement(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    occupancy: Occupancy,
    name: String,
    description: String,
    tags: Vec<String>,
    expires_at: u64,
) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description,
        subject: Subject::Endpoint {
            node_id: [0x2a; 32],
            relay: None,
        },
        occupancy,
        tags,
        visibility,
        issued_at: NOW.saturating_sub(60),
        expires_at,
        seq,
        facts_hash: None,
    }
}

fn sign_valid(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    occupancy: Occupancy,
    name: String,
    description: String,
    tags: Vec<String>,
) -> Result<SignedAnnouncement> {
    let ann = make_announcement(
        key,
        seq,
        visibility,
        occupancy,
        name,
        description,
        tags,
        NOW.saturating_add(3_600),
    );
    SignedAnnouncement::sign(key, ann)
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_ascii_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=10)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn arb_layer() -> impl Strategy<Value = Layer> {
    prop_oneof![
        Just(Layer::Invite),
        Just(Layer::Pkarr),
        any::<[u8; 32]>().prop_map(Layer::Registry),
    ]
}

proptest! {
    #[test]
    fn layer_ordering_and_display_invariants(k1 in any::<[u8; 32]>(), k2 in any::<[u8; 32]>()) {
        let r1 = Layer::Registry(k1);
        let r2 = Layer::Registry(k2);

        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < r1);
        prop_assert!(Layer::Invite < r1);
        prop_assert_eq!(r1.cmp(&r2), k1.cmp(&k2));

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");

        let rendered = r1.to_string();
        prop_assert!(rendered.starts_with("registry "));
        let hex_part = &rendered["registry ".len()..];
        prop_assert_eq!(hex_part.len(), 8);
        prop_assert!(
            hex_part
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let expected_hex = format!(
            "{:02x}{:02x}{:02x}{:02x}",
            k1[0], k1[1], k1[2], k1[3]
        );
        prop_assert_eq!(hex_part, expected_hex.as_str());
    }

    #[test]
    fn arbitrate_is_permutation_invariant_picks_max_seq_and_breaks_ties_by_layer(
        world_seed in 1u8..=200u8,
        invite_seq in proptest::option::of(1u64..=12u64),
        pkarr_seq in proptest::option::of(1u64..=12u64),
        reg_specs in proptest::collection::vec((1u8..=30u8, 1u64..=12u64), 1..=5),
        rotation in 0usize..16usize,
    ) {
        let key = signing_key(world_seed);
        let world_id = key.verifying_key().to_bytes();

        let mut offers: Vec<(Layer, Offer)> = Vec::new();
        let mut expected_candidates: Vec<(Layer, u64)> = Vec::new();

        if let Some(seq) = invite_seq {
            let signed = sign_valid(
                &key,
                seq,
                Visibility::Listed,
                Occupancy::HasRoom,
                "alpha".to_owned(),
                "desc".to_owned(),
                vec!["tag".to_owned()],
            )
            .map_err(|e| TestCaseError::fail(format!("sign invite failed: {e}")))?;
            offers.push((Layer::Invite, Offer::Announcement(signed)));
            expected_candidates.push((Layer::Invite, seq));
        }
        if let Some(seq) = pkarr_seq {
            let signed = sign_valid(
                &key,
                seq,
                Visibility::Listed,
                Occupancy::NearFull,
                "alpha".to_owned(),
                "desc".to_owned(),
                vec!["tag".to_owned()],
            )
            .map_err(|e| TestCaseError::fail(format!("sign pkarr failed: {e}")))?;
            offers.push((Layer::Pkarr, Offer::Announcement(signed)));
            expected_candidates.push((Layer::Pkarr, seq));
        }

        let mut seen_reg_keys = BTreeSet::new();
        for (reg_seed, seq) in reg_specs {
            let reg_key = signing_key(reg_seed.wrapping_add(200)).verifying_key().to_bytes();
            if !seen_reg_keys.insert(reg_key) {
                continue;
            }
            let signed = sign_valid(
                &key,
                seq,
                Visibility::Listed,
                Occupancy::Full,
                "alpha".to_owned(),
                "desc".to_owned(),
                vec!["tag".to_owned()],
            )
            .map_err(|e| TestCaseError::fail(format!("sign registry failed: {e}")))?;
            offers.push((Layer::Registry(reg_key), Offer::Announcement(signed)));
            expected_candidates.push((Layer::Registry(reg_key), seq));
        }

        prop_assume!(!expected_candidates.is_empty());

        let mut rotated = offers.clone();
        let shift = rotation % rotated.len();
        rotated.rotate_left(shift);
        let mut reversed = offers.clone();
        reversed.reverse();

        let res_orig = arbitrate(&world_id, offers, NOW)
            .map_err(|e| TestCaseError::fail(format!("arbitrate orig failed: {e}")))?;
        let res_rot = arbitrate(&world_id, rotated, NOW)
            .map_err(|e| TestCaseError::fail(format!("arbitrate rotated failed: {e}")))?;
        let res_rev = arbitrate(&world_id, reversed, NOW)
            .map_err(|e| TestCaseError::fail(format!("arbitrate reversed failed: {e}")))?;

        prop_assert_eq!(&res_orig, &res_rot);
        prop_assert_eq!(&res_orig, &res_rev);

        // `considered` must be in ascending `Layer` order.
        for pair in res_orig.considered.windows(2) {
            prop_assert!(pair[0].0 <= pair[1].0);
        }

        // Compute expected winner: highest seq, earliest Layer on tie.
        let max_seq = expected_candidates
            .iter()
            .map(|(_, seq)| *seq)
            .max()
            .unwrap_or(0);
        let expected_layer = expected_candidates
            .iter()
            .filter(|(_, seq)| *seq == max_seq)
            .map(|(layer, _)| *layer)
            .min();

        prop_assert_eq!(res_orig.announcement.announcement.seq, max_seq);
        prop_assert_eq!(Some(res_orig.layer), expected_layer);

        let chosen_count = res_orig
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        for (layer, outcome) in &res_orig.considered {
            match outcome {
                Outcome::Chosen => prop_assert_eq!(*layer, res_orig.layer),
                Outcome::Superseded { seq } => {
                    prop_assert!(*seq <= max_seq);
                    if *seq == max_seq {
                        prop_assert!(*layer > res_orig.layer);
                    }
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "unexpected non-candidate outcome: {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn arbitrate_enforces_visibility_world_id_signature_expiry_and_non_veto(
        world_seed in 1u8..=100u8,
        foreign_offset in 1u8..=100u8,
        reg_key_bytes in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
        sig_mask in 1u8..=255u8,
        valid_seq in 1u64..=50u64,
        higher_delta in 1u64..=50u64,
        direct_is_invite in any::<bool>(),
        delist_reason in arb_ascii_word(),
        fail_reason in arb_ascii_word(),
    ) {
        let key = signing_key(world_seed);
        let world_id = key.verifying_key().to_bytes();
        let foreign_key = signing_key(world_seed.wrapping_add(foreign_offset));
        prop_assume!(foreign_key.verifying_key().to_bytes() != world_id);

        let direct_layer = if direct_is_invite {
            Layer::Invite
        } else {
            Layer::Pkarr
        };

        // 1. Unlisted announcement is valid on Invite/Pkarr, refused on Registry.
        let unlisted_direct = sign_valid(
            &key,
            valid_seq,
            Visibility::Unlisted,
            Occupancy::HasRoom,
            "direct".to_owned(),
            "quiet".to_owned(),
            vec!["alpha".to_owned()],
        )
        .map_err(|e| TestCaseError::fail(format!("sign unlisted direct failed: {e}")))?;

        let unlisted_reg = sign_valid(
            &key,
            valid_seq.saturating_add(higher_delta),
            Visibility::Unlisted,
            Occupancy::HasRoom,
            "reg".to_owned(),
            "quiet".to_owned(),
            vec!["alpha".to_owned()],
        )
        .map_err(|e| TestCaseError::fail(format!("sign unlisted reg failed: {e}")))?;

        // 2. Foreign world_id announcement (even with higher seq).
        let foreign_signed = sign_valid(
            &foreign_key,
            valid_seq.saturating_add(higher_delta).saturating_add(1),
            Visibility::Listed,
            Occupancy::HasRoom,
            "foreign".to_owned(),
            "other".to_owned(),
            vec!["beta".to_owned()],
        )
        .map_err(|e| TestCaseError::fail(format!("sign foreign failed: {e}")))?;

        // 3. Modified signature announcement (even with higher seq).
        let mut modified_sig = sign_valid(
            &key,
            valid_seq.saturating_add(higher_delta).saturating_add(2),
            Visibility::Listed,
            Occupancy::HasRoom,
            "modified".to_owned(),
            "other".to_owned(),
            vec!["gamma".to_owned()],
        )
        .map_err(|e| TestCaseError::fail(format!("sign modified failed: {e}")))?;
        modified_sig.signature[sig_byte_idx] ^= sig_mask;

        // 4. Expired announcement (expires_at <= NOW).
        let expired_ann = make_announcement(
            &key,
            valid_seq.saturating_add(higher_delta).saturating_add(3),
            Visibility::Listed,
            Occupancy::HasRoom,
            "expired".to_owned(),
            "old".to_owned(),
            vec!["delta".to_owned()],
            NOW.saturating_sub(1),
        );
        let expired_signed = SignedAnnouncement::sign(&key, expired_ann)
            .map_err(|e| TestCaseError::fail(format!("sign expired failed: {e}")))?;

        let mut k_foreign = reg_key_bytes;
        k_foreign[0] = k_foreign[0].wrapping_add(1);
        let mut k_modified = reg_key_bytes;
        k_modified[0] = k_modified[0].wrapping_add(2);
        let mut k_expired = reg_key_bytes;
        k_expired[0] = k_expired[0].wrapping_add(3);
        let mut k_absent = reg_key_bytes;
        k_absent[0] = k_absent[0].wrapping_add(4);
        let mut k_delisted = reg_key_bytes;
        k_delisted[0] = k_delisted[0].wrapping_add(5);
        let mut k_failed = reg_key_bytes;
        k_failed[0] = k_failed[0].wrapping_add(6);

        let offers = vec![
            (Layer::Registry(reg_key_bytes), Offer::Announcement(unlisted_reg)),
            (Layer::Registry(k_foreign), Offer::Announcement(foreign_signed)),
            (Layer::Registry(k_modified), Offer::Announcement(modified_sig)),
            (Layer::Registry(k_expired), Offer::Announcement(expired_signed)),
            (Layer::Registry(k_absent), Offer::Absent),
            (Layer::Registry(k_delisted), Offer::Delisted(delist_reason.clone())),
            (Layer::Registry(k_failed), Offer::Failed(fail_reason.clone())),
            (direct_layer, Offer::Announcement(unlisted_direct)),
        ];

        let res = arbitrate(&world_id, offers, NOW)
            .map_err(|e| TestCaseError::fail(format!("arbitrate failed: {e}")))?;

        prop_assert_eq!(res.layer, direct_layer);
        prop_assert_eq!(res.announcement.announcement.seq, valid_seq);

        let mut outcome_by_layer = BTreeMap::new();
        for (layer, outcome) in &res.considered {
            outcome_by_layer.insert(*layer, outcome.clone());
        }

        prop_assert_eq!(outcome_by_layer.get(&direct_layer), Some(&Outcome::Chosen));
        prop_assert!(matches!(
            outcome_by_layer.get(&Layer::Registry(reg_key_bytes)),
            Some(Outcome::Refused(_))
        ));
        prop_assert!(matches!(
            outcome_by_layer.get(&Layer::Registry(k_foreign)),
            Some(Outcome::Refused(_))
        ));
        prop_assert!(matches!(
            outcome_by_layer.get(&Layer::Registry(k_modified)),
            Some(Outcome::Refused(_))
        ));
        prop_assert!(matches!(
            outcome_by_layer.get(&Layer::Registry(k_expired)),
            Some(Outcome::Refused(_))
        ));
        prop_assert_eq!(
            outcome_by_layer.get(&Layer::Registry(k_absent)),
            Some(&Outcome::Absent)
        );
        prop_assert_eq!(
            outcome_by_layer.get(&Layer::Registry(k_delisted)),
            Some(&Outcome::Delisted(delist_reason))
        );
        prop_assert_eq!(
            outcome_by_layer.get(&Layer::Registry(k_failed)),
            Some(&Outcome::Failed(fail_reason))
        );
    }

    #[test]
    fn search_and_search_filtered_dedupe_sort_and_case_fold_invariants(
        world_specs in proptest::collection::vec(
            (1u8..=40u8, arb_ascii_word(), arb_ascii_word(), arb_ascii_word(), arb_occupancy(), 1u64..=5u64),
            1..=8
        ),
        query_word in arb_ascii_word(),
        occ_filter in proptest::option::of(arb_occupancy()),
        delist_reason in arb_ascii_word(),
    ) {
        let mut reg_a = Registry::new(signing_key(210), "policy a")
            .map_err(|e| TestCaseError::fail(format!("reg_a new failed: {e}")))?;
        let mut reg_b = Registry::new(signing_key(211), "policy b")
            .map_err(|e| TestCaseError::fail(format!("reg_b new failed: {e}")))?;

        let mut included_worlds = BTreeSet::new();
        for (seed, name, desc, tag, occ, base_seq) in &world_specs {
            let key = signing_key(*seed);
            let wid = key.verifying_key().to_bytes();
            if !included_worlds.insert(wid) {
                continue;
            }
            let ann_a = sign_valid(
                &key,
                *base_seq,
                Visibility::Listed,
                *occ,
                name.clone(),
                desc.clone(),
                vec![tag.clone()],
            )
            .map_err(|e| TestCaseError::fail(format!("sign ann_a failed: {e}")))?;
            reg_a
                .include(ann_a, NOW.saturating_sub(30))
                .map_err(|e| TestCaseError::fail(format!("reg_a include failed: {e}")))?;

            let ann_b = sign_valid(
                &key,
                base_seq.saturating_add(1),
                Visibility::Listed,
                *occ,
                name.clone(),
                desc.clone(),
                vec![tag.clone()],
            )
            .map_err(|e| TestCaseError::fail(format!("sign ann_b failed: {e}")))?;
            reg_b
                .include(ann_b, NOW.saturating_sub(25))
                .map_err(|e| TestCaseError::fail(format!("reg_b include failed: {e}")))?;
        }

        // Delist one dedicated world in reg_a and leave another absent to verify `registry_offer`.
        let delisted_key = signing_key(240);
        let delisted_wid = delisted_key.verifying_key().to_bytes();
        let delisted_ann = sign_valid(
            &delisted_key,
            1,
            Visibility::Listed,
            Occupancy::HasRoom,
            "removed".to_owned(),
            "gone".to_owned(),
            vec!["old".to_owned()],
        )
        .map_err(|e| TestCaseError::fail(format!("sign delisted failed: {e}")))?;
        reg_a
            .include(delisted_ann, NOW.saturating_sub(30))
            .map_err(|e| TestCaseError::fail(format!("reg_a include delisted failed: {e}")))?;
        reg_a
            .delist(delisted_wid, &delist_reason, NOW.saturating_sub(20))
            .map_err(|e| TestCaseError::fail(format!("reg_a delist failed: {e}")))?;

        let absent_wid = signing_key(241).verifying_key().to_bytes();

        let list_a = reg_a
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("reg_a publish failed: {e}")))?;
        let list_b = reg_b
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("reg_b publish failed: {e}")))?;

        prop_assert_eq!(
            registry_offer(&list_a, &delisted_wid),
            Offer::Delisted(delist_reason)
        );
        prop_assert_eq!(registry_offer(&list_a, &absent_wid), Offer::Absent);
        if let Some(&first_wid) = included_worlds.iter().next() {
            prop_assert!(matches!(
                registry_offer(&list_a, &first_wid),
                Offer::Announcement(_)
            ));
        }

        let registries: Vec<SignedRegistryList> = vec![list_a, list_b];
        let resolver = Resolver::new(None, registries.clone());
        prop_assert_eq!(resolver.registries(), registries.as_slice());

        // `search` must match `search_filtered(..., None, ...)`.
        let all_search = search(&registries, "", NOW);
        let all_filtered = search_filtered(&registries, "", None, NOW);
        prop_assert_eq!(&all_search, &all_filtered);
        prop_assert_eq!(all_search.len(), included_worlds.len());

        // Unique world_ids, sorted by (name, world_id), and highest seq chosen.
        let mut seen_wids = BTreeSet::new();
        for entry in &all_search {
            let ann = &entry.announcement.announcement;
            prop_assert!(seen_wids.insert(ann.world_id));
            prop_assert_eq!(ann.visibility, Visibility::Listed);
            prop_assert!(ann.expires_at > NOW);
        }
        for pair in all_search.windows(2) {
            let a = &pair[0].announcement.announcement;
            let b = &pair[1].announcement.announcement;
            prop_assert!((&a.name, &a.world_id) <= (&b.name, &b.world_id));
        }

        // Case and outer-whitespace invariance for ASCII queries.
        let upper_padded = format!("  {}  ", query_word.to_ascii_uppercase());
        let res_lower = search_filtered(&registries, &query_word, occ_filter, NOW);
        let res_upper = search_filtered(&registries, &upper_padded, occ_filter, NOW);
        prop_assert_eq!(&res_lower, &res_upper);

        if let Some(wanted) = occ_filter {
            for entry in &res_lower {
                prop_assert_eq!(entry.announcement.announcement.occupancy, wanted);
            }
        }
    }

    #[test]
    fn layer_ordering_is_total_and_antisymmetric(a in arb_layer(), b in arb_layer()) {
        prop_assert_eq!(a == b, a.cmp(&b).is_eq());
        prop_assert_eq!(a < b, b > a);
    }
}

#[test]
fn arbitrate_empty_offers_errors() -> Result<()> {
    let wid = signing_key(1).verifying_key().to_bytes();
    let Err(err) = arbitrate(&wid, Vec::new(), NOW) else {
        anyhow::bail!("expected empty offers to return an error");
    };
    ensure!(
        err.to_string().contains("no discovery layer was asked"),
        "unexpected error message: {err:#}"
    );
    Ok(())
}

#[test]
fn arbitrate_all_absent_or_failed_reports_each_layer() -> Result<()> {
    let wid = signing_key(2).verifying_key().to_bytes();
    let reg_key = signing_key(3).verifying_key().to_bytes();
    let offers = vec![
        (
            Layer::Registry(reg_key),
            Offer::Delisted("closed".to_owned()),
        ),
        (Layer::Pkarr, Offer::Failed("timeout".to_owned())),
        (Layer::Invite, Offer::Absent),
    ];
    let Err(err) = arbitrate(&wid, offers, NOW) else {
        anyhow::bail!("expected error when no layer serves a valid announcement");
    };
    let msg = err.to_string();
    ensure!(msg.contains("invite link"), "missing invite link in: {msg}");
    ensure!(msg.contains("pkarr"), "missing pkarr in: {msg}");
    ensure!(msg.contains("registry "), "missing registry in: {msg}");
    Ok(())
}

#[test]
fn resolver_new_empty_has_no_registries() -> Result<()> {
    let resolver = Resolver::new(None, Vec::new());
    ensure!(
        resolver.registries().is_empty(),
        "expected empty registries"
    );
    Ok(())
}
