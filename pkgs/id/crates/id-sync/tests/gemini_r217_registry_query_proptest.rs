//! Property-based integration tests for `id_sync::registry_query` (Refs #10712).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_for(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pubkey_for(seed: u8) -> [u8; 32] {
    key_for(seed).verifying_key().to_bytes()
}

fn make_announcement(
    seed: u8,
    name: &str,
    description: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = key_for(seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign announcement failed: {err}")))
}

fn make_registry(seed: u8) -> Result<Registry, TestCaseError> {
    Registry::new(key_for(seed), "property test registry")
        .map_err(|err| TestCaseError::fail(format!("registry creation failed: {err}")))
}

fn include_world(
    reg: &mut Registry,
    ann: SignedAnnouncement,
    at: u64,
) -> Result<u64, TestCaseError> {
    reg.include(ann, at)
        .map_err(|err| TestCaseError::fail(format!("registry include failed: {err}")))
}

fn delist_world(
    reg: &mut Registry,
    world_id: [u8; 32],
    reason: &str,
    at: u64,
) -> Result<u64, TestCaseError> {
    reg.delist(world_id, reason, at)
        .map_err(|err| TestCaseError::fail(format!("registry delist failed: {err}")))
}

fn publish_list(reg: &mut Registry, at: u64) -> Result<SignedRegistryList, TestCaseError> {
    reg.publish(at)
        .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err}")))
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #[test]
    fn union_picks_highest_seq_and_preserves_attribution_without_veto(
        seq_a in 1_u64..500,
        seq_b in 1_u64..500,
        occ in occupancy_strategy(),
        reason in "[a-z]{3,12}",
    ) {
        let issued = BASE_NOW - 100;
        let lifetime = 3_600_u64;
        let world_seed = 42_u8;
        let wid = pubkey_for(world_seed);

        let mut reg_a = make_registry(1)?;
        let mut reg_b = make_registry(2)?;
        let mut reg_c = make_registry(3)?;
        let mut reg_d = make_registry(4)?;

        let ann_a = make_announcement(world_seed, "harbor", "alpha", seq_a, occ, issued, lifetime)?;
        let ann_b = make_announcement(world_seed, "harbor", "beta", seq_b, occ, issued, lifetime)?;
        include_world(&mut reg_a, ann_a, issued + 10)?;
        include_world(&mut reg_b, ann_b, issued + 20)?;
        delist_world(&mut reg_c, wid, &reason, issued + 30)?;

        let lists = vec![
            publish_list(&mut reg_a, BASE_NOW - 10)?,
            publish_list(&mut reg_b, BASE_NOW - 10)?,
            publish_list(&mut reg_c, BASE_NOW - 10)?,
            publish_list(&mut reg_d, BASE_NOW - 10)?,
        ];

        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 4);
        prop_assert_eq!(row.attribution[0].0, pubkey_for(1));
        prop_assert_eq!(row.attribution[1].0, pubkey_for(2));
        prop_assert_eq!(row.attribution[2].0, pubkey_for(3));
        prop_assert_eq!(row.attribution[3].0, pubkey_for(4));

        match &row.attribution[0].1 {
            Standing::Listed { seq, .. } => prop_assert_eq!(*seq, seq_a),
            other => return Err(TestCaseError::fail(format!("expected Listed for reg_a, got {other:?}"))),
        }
        match &row.attribution[1].1 {
            Standing::Listed { seq, .. } => prop_assert_eq!(*seq, seq_b),
            other => return Err(TestCaseError::fail(format!("expected Listed for reg_b, got {other:?}"))),
        }
        match &row.attribution[2].1 {
            Standing::Delisted { reason: got_reason, .. } => prop_assert_eq!(got_reason, &reason),
            other => return Err(TestCaseError::fail(format!("expected Delisted for reg_c, got {other:?}"))),
        }
        prop_assert_eq!(&row.attribution[3].1, &Standing::Silent);
        prop_assert_eq!(row.listed_by(), vec![pubkey_for(1), pubkey_for(2)]);
    }

    #[test]
    fn rows_sort_by_name_then_world_id_and_freshness_matches_announcement(
        names in prop::collection::vec("[a-z]{2,8}", 2..6),
        age_offsets in prop::collection::vec(0_u64..500, 2..6),
    ) {
        let count = names.len().min(age_offsets.len());
        let mut reg = make_registry(10)?;
        for idx in 0..count {
            let seed = u8::try_from(idx + 20)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let issued = BASE_NOW.saturating_sub(age_offsets[idx]);
            let ann = make_announcement(
                seed,
                &names[idx],
                "desc",
                u64::try_from(idx + 1)
                    .map_err(|err| TestCaseError::fail(format!("seq overflow: {err}")))?,
                Occupancy::HasRoom,
                issued,
                3_600,
            )?;
            include_world(&mut reg, ann, issued)?;
        }
        let lists = vec![publish_list(&mut reg, BASE_NOW)?];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), count);

        for pair in rows.windows(2) {
            let a = &pair[0].shown.announcement.announcement;
            let b = &pair[1].shown.announcement.announcement;
            prop_assert!(
                (a.name.as_str(), a.world_id) <= (b.name.as_str(), b.world_id),
                "rows out of order"
            );
        }

        for row in &rows {
            let ann = &row.shown.announcement.announcement;
            let fresh = row.freshness(BASE_NOW);
            prop_assert_eq!(fresh.seq, ann.seq);
            prop_assert_eq!(fresh.issued_at, ann.issued_at);
            prop_assert_eq!(fresh.age, BASE_NOW.saturating_sub(ann.issued_at));
        }
    }

    #[test]
    fn staleness_bound_and_list_freshness_threshold(
        lifetimes in prop::collection::vec(60_u64..=10_000, 0..5),
        copy_age in 0_u64..=15_000,
    ) {
        let mut reg = make_registry(15)?;
        let published_at = BASE_NOW;
        for (idx, &life) in lifetimes.iter().enumerate() {
            let seed = u8::try_from(idx + 50)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let ann = make_announcement(
                seed,
                "world",
                "desc",
                1,
                Occupancy::HasRoom,
                published_at - 10,
                life,
            )?;
            include_world(&mut reg, ann, published_at - 5)?;
        }
        let signed = publish_list(&mut reg, published_at)?;
        let expected_bound = lifetimes.iter().copied().max().unwrap_or(MAX_LIFETIME_SECONDS);
        prop_assert_eq!(staleness_bound(&signed.list), expected_bound);

        let now = published_at.saturating_add(copy_age);
        let result = list_freshness(&signed, now);
        if copy_age > expected_bound {
            match result {
                Err(stale) => {
                    prop_assert_eq!(stale.bound, expected_bound);
                    prop_assert_eq!(stale.list.copy_age, copy_age);
                    prop_assert_eq!(stale.list.registry_key, signed.list.registry_key);
                }
                Ok(_) => return Err(TestCaseError::fail("expected StaleList error")),
            }
        } else {
            match result {
                Ok(fresh) => {
                    prop_assert_eq!(fresh.copy_age, copy_age);
                    prop_assert_eq!(fresh.published_at, published_at);
                    prop_assert_eq!(fresh.seq, signed.list.seq);
                }
                Err(err) => return Err(TestCaseError::fail(format!("unexpected stale: {err}"))),
            }
        }
    }

    #[test]
    fn fresh_search_partitions_lists_and_excludes_refused_keys(
        stale_age in 500_u64..=2_000,
        fresh_age in 0_u64..=200,
    ) {
        let lifetime = 300_u64;
        let query_now = BASE_NOW + 5_000;

        let mut reg_stale = make_registry(21)?;
        let stale_pub = query_now - stale_age;
        let stale_ann = make_announcement(
            70,
            "staleworld",
            "old",
            1,
            Occupancy::HasRoom,
            stale_pub - 10,
            lifetime,
        )?;
        include_world(&mut reg_stale, stale_ann, stale_pub - 5)?;

        let mut reg_fresh = make_registry(22)?;
        let fresh_pub = query_now - fresh_age;
        let fresh_ann = make_announcement(
            71,
            "freshworld",
            "live",
            1,
            Occupancy::HasRoom,
            fresh_pub - 10,
            lifetime,
        )?;
        include_world(&mut reg_fresh, fresh_ann, fresh_pub - 5)?;

        let lists = vec![
            publish_list(&mut reg_stale, stale_pub)?,
            publish_list(&mut reg_fresh, fresh_pub)?,
        ];
        let search = fresh_search(&lists, "", None, query_now);

        prop_assert_eq!(search.lists.len() + search.refused.len(), 2);
        prop_assert_eq!(search.refused.len(), 1);
        prop_assert_eq!(search.refused[0].list.registry_key, pubkey_for(21));
        prop_assert_eq!(search.lists.len(), 1);
        prop_assert_eq!(search.lists[0].registry_key, pubkey_for(22));

        for row in &search.rows {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, pubkey_for(22));
        }
    }

    #[test]
    fn filters_evaluate_against_shown_highest_seq_announcement(
        low_seq in 1_u64..100,
        delta in 1_u64..100,
    ) {
        let high_seq = low_seq + delta;
        let issued = BASE_NOW - 100;
        let mut reg_old = make_registry(31)?;
        let mut reg_new = make_registry(32)?;

        let old_ann = make_announcement(
            80,
            "oldtoken",
            "superseded",
            low_seq,
            Occupancy::HasRoom,
            issued,
            3_600,
        )?;
        let new_ann = make_announcement(
            80,
            "newtoken",
            "current",
            high_seq,
            Occupancy::Full,
            issued,
            3_600,
        )?;
        include_world(&mut reg_old, old_ann, issued + 1)?;
        include_world(&mut reg_new, new_ann, issued + 2)?;

        let lists = vec![
            publish_list(&mut reg_old, BASE_NOW - 10)?,
            publish_list(&mut reg_new, BASE_NOW - 10)?,
        ];

        prop_assert!(attributed_search(&lists, "oldtoken", None, BASE_NOW).is_empty());
        prop_assert!(attributed_search(&lists, "", Some(Occupancy::HasRoom), BASE_NOW).is_empty());
        let matched = attributed_search(&lists, "newtoken", Some(Occupancy::Full), BASE_NOW);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0].shown.announcement.announcement.seq, high_seq);
    }

    #[test]
    fn expired_entries_report_silent_and_never_surface(
        short_life in 60_u64..=300,
        extra_life in 500_u64..=2_000,
    ) {
        let issued = BASE_NOW - 1_000;
        let query_now = issued + short_life;

        let mut reg_expired = make_registry(41)?;
        let mut reg_live = make_registry(42)?;

        let expired_ann = make_announcement(
            90,
            "beacon",
            "short",
            5,
            Occupancy::HasRoom,
            issued,
            short_life,
        )?;
        let live_ann = make_announcement(
            90,
            "beacon",
            "long",
            2,
            Occupancy::HasRoom,
            issued,
            short_life + extra_life,
        )?;
        include_world(&mut reg_expired, expired_ann, issued + 1)?;
        include_world(&mut reg_live, live_ann, issued + 1)?;

        let list_expired = publish_list(&mut reg_expired, issued + 10)?;
        let list_live = publish_list(&mut reg_live, issued + 10)?;

        // Expired-only query produces zero rows.
        prop_assert!(attributed_search(std::slice::from_ref(&list_expired), "", None, query_now).is_empty());

        // With a live registry alongside, the expired registry is Silent and does not win seq.
        let combined = vec![list_expired, list_live];
        let rows = attributed_search(&combined, "", None, query_now);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, 2);
        prop_assert_eq!(&rows[0].attribution[0].1, &Standing::Silent);
        prop_assert_eq!(rows[0].listed_by(), vec![pubkey_for(42)]);
    }
}
