//! Property-based integration tests for `id_sync::registry_query` (Crate Audit 1A).
//!
//! Covers `staleness_bound` and `list_freshness` boundary checks,
//! `attributed_search` union + highest-`seq` arbitration, per-registry
//! attribution order and tombstone non-veto, deterministic `(name, world_id)`
//! sorting, occupancy filtering, `AttributedRow::freshness`, and `fresh_search`
//! stale-list exclusion.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::NearFull),
        Just(Occupancy::HasRoom),
        Just(Occupancy::Full),
    ]
}

fn make_world(
    seed: u8,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {err}")))
}

fn make_registry(seed: u8) -> Result<(Registry, [u8; 32]), TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let pubkey = key.verifying_key().to_bytes();
    let reg = Registry::new(key, "audit registry")
        .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
    Ok((reg, pubkey))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// `staleness_bound` equals `MAX_LIFETIME_SECONDS` for empty lists and the
    /// maximum announcement lifetime for populated lists; `list_freshness`
    /// accepts ages `<= bound` and refuses ages `> bound`.
    #[test]
    fn staleness_bound_and_list_freshness_boundaries(
        reg_seed in 1_u8..=50_u8,
        life1 in 60_u64..=3_600_u64,
        life2 in 60_u64..=7_200_u64,
        extra_age in 1_u64..=1_000_u64,
    ) {
        let (mut empty_reg, _) = make_registry(reg_seed)?;
        let empty_list = empty_reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish empty failed: {err}")))?;
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);
        prop_assert!(list_freshness(&empty_list, BASE_NOW.saturating_add(MAX_LIFETIME_SECONDS)).is_ok());
        prop_assert!(
            list_freshness(
                &empty_list,
                BASE_NOW
                    .saturating_add(MAX_LIFETIME_SECONDS)
                    .saturating_add(extra_age)
            )
            .is_err()
        );

        let (mut reg, pubkey) = make_registry(reg_seed.wrapping_add(1))?;
        let w1 = make_world(
            10,
            "alpha",
            1,
            Occupancy::HasRoom,
            BASE_NOW.saturating_sub(10),
            BASE_NOW.saturating_sub(10).saturating_add(life1),
        )?;
        let w2 = make_world(
            11,
            "beta",
            1,
            Occupancy::NearFull,
            BASE_NOW.saturating_sub(10),
            BASE_NOW.saturating_sub(10).saturating_add(life2),
        )?;
        reg.include(w1, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include w1 failed: {err}")))?;
        reg.include(w2, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include w2 failed: {err}")))?;
        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish populated failed: {err}")))?;

        let expected_bound = life1.max(life2);
        prop_assert_eq!(staleness_bound(&published.list), expected_bound);

        let at_bound = BASE_NOW.saturating_add(expected_bound);
        let Ok(fresh) = list_freshness(&published, at_bound) else {
            return Err(TestCaseError::fail("list at exact staleness bound should be fresh"));
        };
        prop_assert_eq!(fresh.registry_key, pubkey);
        prop_assert_eq!(fresh.published_at, BASE_NOW);
        prop_assert_eq!(fresh.copy_age, expected_bound);

        let past_bound = at_bound.saturating_add(extra_age);
        let Err(stale) = list_freshness(&published, past_bound) else {
            return Err(TestCaseError::fail("list past staleness bound should be refused"));
        };
        prop_assert_eq!(stale.bound, expected_bound);
        prop_assert_eq!(stale.list.copy_age, expected_bound.saturating_add(extra_age));
    }

    /// `attributed_search` arbitrates highest `seq`, preserves per-registry
    /// attribution order (including non-veto tombstones and silent registries),
    /// and computes exact `RowFreshness`.
    #[test]
    fn attributed_search_arbitrates_seq_and_preserves_attribution(
        seq_a in 1_u64..=100_u64,
        seq_b in 1_u64..=100_u64,
        occ in arb_occupancy(),
        age_offset in 0_u64..=500_u64,
    ) {
        let issued_at = BASE_NOW.saturating_sub(age_offset);
        let expires_at = BASE_NOW.saturating_add(3_600);

        let (mut reg_a, key_a) = make_registry(1)?;
        let (mut reg_b, key_b) = make_registry(2)?;
        let (mut reg_delist, key_delist) = make_registry(3)?;
        let (mut reg_silent, key_silent) = make_registry(4)?;

        let wa = make_world(20, "harbor", seq_a, occ, issued_at, expires_at)?;
        let wb = make_world(20, "harbor", seq_b, occ, issued_at, expires_at)?;
        let wd = make_world(20, "harbor", 1, occ, issued_at, expires_at)?;
        let wid = wa.announcement.world_id;

        reg_a
            .include(wa, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include a failed: {err}")))?;
        reg_b
            .include(wb, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include b failed: {err}")))?;
        reg_delist
            .include(wd, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include delist failed: {err}")))?;
        reg_delist
            .delist(wid, "policy", BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;

        let lists = vec![
            reg_a
                .publish(BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("publish a failed: {err}")))?,
            reg_b
                .publish(BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("publish b failed: {err}")))?,
            reg_delist
                .publish(BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("publish delist failed: {err}")))?,
            reg_silent
                .publish(BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("publish silent failed: {err}")))?,
        ];

        let rows = attributed_search(&lists, "", Some(occ), BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.listed_by(), vec![key_a, key_b]);

        let freshness = row.freshness(BASE_NOW);
        prop_assert_eq!(freshness.seq, seq_a.max(seq_b));
        prop_assert_eq!(freshness.issued_at, issued_at);
        prop_assert_eq!(freshness.age, age_offset);

        let keys: Vec<[u8; 32]> = row.attribution.iter().map(|(k, _)| *k).collect();
        prop_assert_eq!(keys, vec![key_a, key_b, key_delist, key_silent]);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Listed standing for registry a");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Listed standing for registry b");
        prop_assert!(matches!(
            &row.attribution[2].1,
            Standing::Delisted { reason, .. } if reason == "policy"
        ), "expected Delisted standing with policy reason");
        prop_assert_eq!(&row.attribution[3].1, &Standing::Silent);
    }

    /// `fresh_search` drops stale lists from both served `lists` and row
    /// `attribution`, placing them in `refused`, and orders rows by `(name, world_id)`.
    #[test]
    fn fresh_search_excludes_stale_lists_and_orders_deterministically(
        name_a in "[a-z]{2,8}",
        name_b in "[a-z]{2,8}",
    ) {
        let (mut fresh_reg, fresh_key) = make_registry(10)?;
        let (mut stale_reg, stale_key) = make_registry(11)?;

        let w1 = make_world(
            30,
            &name_a,
            1,
            Occupancy::HasRoom,
            BASE_NOW.saturating_sub(10),
            BASE_NOW.saturating_add(1_000),
        )?;
        let w2 = make_world(
            31,
            &name_b,
            1,
            Occupancy::HasRoom,
            BASE_NOW.saturating_sub(10),
            BASE_NOW.saturating_add(1_000),
        )?;
        fresh_reg
            .include(w1, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include w1 failed: {err}")))?;
        fresh_reg
            .include(w2, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include w2 failed: {err}")))?;

        let stale_pub_at = BASE_NOW.saturating_sub(5_000);
        let w_stale = make_world(
            32,
            "staleworld",
            1,
            Occupancy::HasRoom,
            stale_pub_at,
            stale_pub_at.saturating_add(300),
        )?;
        stale_reg
            .include(w_stale, stale_pub_at)
            .map_err(|err| TestCaseError::fail(format!("include stale failed: {err}")))?;

        let lists = vec![
            fresh_reg
                .publish(BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("publish fresh failed: {err}")))?,
            stale_reg
                .publish(stale_pub_at)
                .map_err(|err| TestCaseError::fail(format!("publish stale failed: {err}")))?,
        ];

        let res = fresh_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.lists[0].registry_key, fresh_key);
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, stale_key);
        prop_assert_eq!(res.rows.len(), 2);

        for row in &res.rows {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, fresh_key);
        }

        let a0 = &res.rows[0].shown.announcement.announcement;
        let a1 = &res.rows[1].shown.announcement.announcement;
        prop_assert!((&a0.name, a0.world_id) <= (&a1.name, a1.world_id));
    }
}
