//! Property-based tests for `id_sync::registry_view` (Crate Audit 1A).
//!
//! Verifies `normalized_name` idempotence and whitespace collapsing,
//! `registry_view::query` filtering, `SHORT_ID_CHARS` truncation, lookalike
//! collision reporting, and `registry_view::detail` exact/prefix/error paths.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_signed_world(
    seed: [u8; 32],
    name: &str,
    tag: &str,
    occupancy: Occupancy,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("description for {name}"),
            subject: Subject::Endpoint {
                node_id: [8_u8; 32],
                relay: None,
            },
            occupancy,
            tags: vec![tag.to_owned()],
            visibility: Visibility::Listed,
            issued_at: BASE_NOW.saturating_sub(60),
            expires_at: BASE_NOW.saturating_add(3_600),
            seq: 1,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign world failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalized_name_is_idempotent_and_collapses_whitespace(
        a in "[A-Za-z0-9]{1,8}",
        b in "[A-Za-z0-9]{1,8}",
        pad_left in "[ \t]{0,3}",
        pad_mid in "[ \t]{1,4}",
        pad_right in "[ \t]{0,3}",
    ) {
        let raw = format!("{pad_left}{a}{pad_mid}{b}{pad_right}");
        let norm = normalized_name(&raw);
        let norm_again = normalized_name(&norm);
        prop_assert_eq!(&norm, &norm_again);
        prop_assert_eq!(norm, format!("{} {}", a.to_lowercase(), b.to_lowercase()));
    }

    #[test]
    fn query_filters_short_id_and_lookalikes(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed_a in prop::array::uniform32(any::<u8>()),
        world_seed_b in prop::array::uniform32(any::<u8>()),
        shared_name in "[A-Za-z]{3,10}",
        tag_a in "[a-z]{3,8}",
        tag_b in "[a-z]{3,8}",
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
    ) {
        prop_assume!(world_seed_a != world_seed_b);
        prop_assume!(tag_a != tag_b);

        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut registry = Registry::new(reg_key, "audit policy")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        let world_a = make_signed_world(world_seed_a, &shared_name, &tag_a, occ_a)?;
        let variant_name = format!("  {}  ", shared_name.to_uppercase());
        let world_b = make_signed_world(world_seed_b, &variant_name, &tag_b, occ_b)?;

        registry
            .include(world_a, BASE_NOW.saturating_sub(30))
            .map_err(|err| TestCaseError::fail(format!("include a failed: {err}")))?;
        registry
            .include(world_b, BASE_NOW.saturating_sub(20))
            .map_err(|err| TestCaseError::fail(format!("include b failed: {err}")))?;
        let signed_list = registry
            .publish(BASE_NOW.saturating_sub(10))
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let all = query(&[signed_list.clone()], &RegistryFilter::default(), BASE_NOW);
        prop_assert_eq!(all.lists.len(), 1);
        prop_assert!(all.refused.is_empty());
        prop_assert_eq!(all.rows.len(), 2);

        for row in &all.rows {
            prop_assert_eq!(row.world_id.len(), 64);
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert_eq!(row.age, 60);
            prop_assert_eq!(row.lookalikes.len(), 1);
            prop_assert_ne!(&row.lookalikes[0], &row.world_id);
        }

        let by_tag = query(
            &[signed_list.clone()],
            &RegistryFilter {
                q: String::new(),
                tag: Some(tag_a.to_uppercase()),
                occupancy: None,
            },
            BASE_NOW,
        );
        prop_assert_eq!(by_tag.rows.len(), 1);
        prop_assert!(by_tag.rows[0].tag_hint.is_some());

        let by_occ = query(
            &[signed_list],
            &RegistryFilter {
                q: String::new(),
                tag: None,
                occupancy: Some(occ_a),
            },
            BASE_NOW,
        );
        let expected_occ_count = if occ_a == occ_b { 2 } else { 1 };
        prop_assert_eq!(by_occ.rows.len(), expected_occ_count);
        for row in &by_occ.rows {
            prop_assert_eq!(row.occupancy, occ_a);
        }
    }

    #[test]
    fn detail_lookup_and_error_paths(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        bad_text in "[g-zG-Z]{1,8}",
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut registry = Registry::new(reg_key, "detail policy")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
        let world = make_signed_world(world_seed, "Harbor", "sail", Occupancy::HasRoom)?;
        registry
            .include(world, BASE_NOW.saturating_sub(30))
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        let signed_list = registry
            .publish(BASE_NOW.saturating_sub(10))
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        prop_assert!(matches!(
            detail(&[signed_list.clone()], "", BASE_NOW),
            Err(DetailError::NotHex(_))
        ));
        prop_assert!(matches!(
            detail(&[signed_list.clone()], &bad_text, BASE_NOW),
            Err(DetailError::NotHex(_))
        ));

        let full_view = query(&[signed_list.clone()], &RegistryFilter::default(), BASE_NOW);
        prop_assert_eq!(full_view.rows.len(), 1);
        let target_id = full_view.rows[0].world_id.clone();

        let found = detail(
            &[signed_list.clone()],
            &format!("  {}  ", target_id.to_uppercase()),
            BASE_NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("detail failed: {err}")))?;
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(&found.rows[0].world_id, &target_id);

        let missing_hex = if target_id.starts_with('0') {
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
        } else {
            "0000000000000000000000000000000000000000000000000000000000000000"
        };
        prop_assert!(matches!(
            detail(&[signed_list], missing_hex, BASE_NOW),
            Err(DetailError::NotFound(_))
        ));
    }
}
