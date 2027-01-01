//! Property-based tests for `id_sync::registry_query` (Run 171 audit, Refs #10712).
//!
//! Covers attributed union search, per-registry standing (`Listed` / `Delisted` /
//! `Silent`), highest-`seq` arbitration, opinion-free `(name, world_id)` ordering,
//! shown-only filtering, `staleness_bound` / `list_freshness` refusal boundaries,
//! and `fresh_search` stale-list exclusion.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, RegistryEntry, RegistryList, SignedRegistryList};
use id_sync::registry_query::{
    ListFreshness, RowFreshness, StaleList, Standing, attributed_search, fresh_search,
    list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn world_id(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn registry_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_world(
    seed: u8,
    name: &str,
    description: &str,
    tags: Vec<String>,
    seq: u64,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed.wrapping_add(100); 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))
}

fn make_registry(seed: u8) -> Result<Registry, TestCaseError> {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "audit policy")
        .map_err(|err| TestCaseError::fail(format!("registry init failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_staleness_bound_equals_max_lifetime_or_default(
        lifetimes in prop::collection::vec(60u64..=MAX_LIFETIME_SECONDS, 0..=5),
    ) {
        let mut reg = make_registry(1)?;
        for (idx, &lifetime) in lifetimes.iter().enumerate() {
            let seed = u8::try_from(idx + 11)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let issued_at = BASE_NOW - 30;
            let expires_at = issued_at + lifetime;
            let ann = make_world(
                seed,
                &format!("world-{idx}"),
                "desc",
                vec!["tag".to_owned()],
                1,
                Occupancy::HasRoom,
                Visibility::Listed,
                issued_at,
                expires_at,
            )?;
            reg.include(ann, BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        }
        let signed = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let expected = lifetimes
            .iter()
            .copied()
            .max()
            .unwrap_or(MAX_LIFETIME_SECONDS);
        prop_assert_eq!(staleness_bound(&signed.list), expected);
    }

    #[test]
    fn prop_list_freshness_threshold_boundary_and_error_display(
        lifetime in 120u64..=86_400u64,
        clock_ahead in 1u64..=500u64,
        excess in 1u64..=10_000u64,
    ) {
        let mut reg = make_registry(2)?;
        let issued_at = BASE_NOW - 60;
        let expires_at = issued_at + lifetime;
        let ann = make_world(
            21,
            "harbor",
            "harbor desc",
            vec!["sailing".to_owned()],
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            expires_at,
        )?;
        reg.include(ann, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        let published_at = BASE_NOW;
        let signed = reg
            .publish(published_at)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let bound = staleness_bound(&signed.list);
        prop_assert_eq!(bound, lifetime);

        // Clock behind `published_at` saturates `copy_age` to 0 and is fresh.
        let before = list_freshness(&signed, published_at.saturating_sub(clock_ahead));
        prop_assert_eq!(
            before,
            Ok(ListFreshness {
                registry_key: registry_key(2),
                seq: signed.list.seq,
                published_at,
                copy_age: 0,
            })
        );

        // Exactly at `bound` is still fresh.
        let at_bound = list_freshness(&signed, published_at + bound);
        prop_assert_eq!(
            at_bound,
            Ok(ListFreshness {
                registry_key: registry_key(2),
                seq: signed.list.seq,
                published_at,
                copy_age: bound,
            })
        );

        // Strictly past `bound` is refused with `StaleList` whose Display names both values.
        let stale_now = published_at + bound + excess;
        let stale = list_freshness(&signed, stale_now);
        let expected_age = bound + excess;
        let expected_err = StaleList {
            list: ListFreshness {
                registry_key: registry_key(2),
                seq: signed.list.seq,
                published_at,
                copy_age: expected_age,
            },
            bound,
        };
        prop_assert_eq!(stale, Err(expected_err));
        let rendered = expected_err.to_string();
        let age_text = format!("{expected_age}s old");
        prop_assert!(rendered.contains(&age_text));
        let bound_text = format!("{bound}s announcement lifetime");
        prop_assert!(rendered.contains(&bound_text));
    }

    #[test]
    fn prop_attributed_search_union_highest_seq_and_opinion_free_order(
        seq_a in 1u64..=500u64,
        seq_b in 1u64..=500u64,
        occ_a in occupancy_strategy(),
        occ_b in occupancy_strategy(),
    ) {
        let mut reg_a = make_registry(1)?;
        let mut reg_b = make_registry(2)?;
        let mut reg_c = make_registry(3)?;

        // World 11 present in both A and B with possibly different seqs; world 12 only in B.
        let w11_a = make_world(
            11,
            "beta",
            "beta desc",
            vec!["mesh".to_owned()],
            seq_a,
            occ_a,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        let w11_b = make_world(
            11,
            "beta",
            "beta desc",
            vec!["mesh".to_owned()],
            seq_b,
            occ_b,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        let w12_b = make_world(
            12,
            "alpha",
            "alpha desc",
            vec!["mesh".to_owned()],
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;

        reg_a
            .include(w11_a, BASE_NOW - 50)
            .map_err(|err| TestCaseError::fail(format!("include a failed: {err}")))?;
        reg_b
            .include(w11_b, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include b11 failed: {err}")))?;
        reg_b
            .include(w12_b, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include b12 failed: {err}")))?;

        let lists = vec![
            reg_a
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish a: {err}")))?,
            reg_b
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish b: {err}")))?,
            reg_c
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish c: {err}")))?,
        ];

        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 2);

        // Opinion-free ordering: "alpha" before "beta".
        prop_assert_eq!(rows[0].shown.announcement.announcement.world_id, world_id(12));
        prop_assert_eq!(rows[1].shown.announcement.announcement.world_id, world_id(11));

        // Highest seq wins for world 11; each registry's own seq stays visible in attribution.
        prop_assert_eq!(
            rows[1].shown.announcement.announcement.seq,
            seq_a.max(seq_b)
        );
        prop_assert_eq!(rows[1].attribution.len(), 3);
        prop_assert_eq!(rows[1].attribution[0].0, registry_key(1));
        prop_assert_eq!(rows[1].attribution[1].0, registry_key(2));
        prop_assert_eq!(rows[1].attribution[2].0, registry_key(3));
        prop_assert!(
            matches!(
                rows[1].attribution[0].1,
                Standing::Listed { seq, .. } if seq == seq_a
            ),
            "expected attribution[0] Listed at seq_a"
        );
        prop_assert!(
            matches!(
                rows[1].attribution[1].1,
                Standing::Listed { seq, .. } if seq == seq_b
            ),
            "expected attribution[1] Listed at seq_b"
        );
        prop_assert_eq!(&rows[1].attribution[2].1, &Standing::Silent);
        prop_assert_eq!(rows[1].listed_by(), vec![registry_key(1), registry_key(2)]);
        prop_assert_eq!(rows[0].listed_by(), vec![registry_key(2)]);
    }

    #[test]
    fn prop_tombstone_is_opinion_never_veto_and_delisted_everywhere_hides(
        reason in "[a-z ]{3,24}",
        seq in 1u64..=100u64,
    ) {
        let mut reg_a = make_registry(1)?;
        let mut reg_b = make_registry(2)?;

        let w = make_world(
            31,
            "harbor",
            "harbor world",
            vec!["sea".to_owned()],
            seq,
            Occupancy::HasRoom,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        reg_a
            .include(w.clone(), BASE_NOW - 50)
            .map_err(|err| TestCaseError::fail(format!("include a: {err}")))?;
        reg_a
            .delist(world_id(31), &reason, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("delist a: {err}")))?;
        reg_b
            .include(w, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include b: {err}")))?;

        let lists = vec![
            reg_a
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish a: {err}")))?,
            reg_b
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish b: {err}")))?,
        ];

        // While B still lists the world live, the row stands and carries A's tombstone reason.
        let rows = attributed_search(&lists, "harbor", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert!(
            matches!(
                &rows[0].attribution[0],
                (k, Standing::Delisted { reason: r, .. }) if *k == registry_key(1) && r == &reason
            ),
            "expected attribution[0] Delisted by registry 1 with the tombstone reason"
        );
        prop_assert!(
            matches!(
                &rows[0].attribution[1],
                (k, Standing::Listed { seq: s, .. }) if *k == registry_key(2) && *s == seq
            ),
            "expected attribution[1] Listed by registry 2 at seq"
        );
        prop_assert_eq!(rows[0].listed_by(), vec![registry_key(2)]);

        // Querying only the delisting registry yields no row.
        prop_assert!(attributed_search(&lists[..1], "harbor", None, BASE_NOW).is_empty());
    }

    #[test]
    fn prop_expired_or_unlisted_entries_leave_registry_silent(
        early_ttl in 60u64..=300u64,
        late_ttl in 600u64..=3_600u64,
    ) {
        let mut reg_a = make_registry(1)?;
        let mut reg_b = make_registry(2)?;

        let issued_at = BASE_NOW - 50;
        let w_long = make_world(
            41,
            "beacon",
            "beacon world",
            vec!["nav".to_owned()],
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            BASE_NOW + late_ttl,
        )?;
        let w_short = make_world(
            41,
            "beacon",
            "beacon world",
            vec!["nav".to_owned()],
            2,
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            BASE_NOW + early_ttl,
        )?;
        reg_a
            .include(w_long, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include a: {err}")))?;
        reg_b
            .include(w_short, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include b: {err}")))?;

        let list_a = reg_a
            .publish(BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("publish a: {err}")))?;
        let list_b = reg_b
            .publish(BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("publish b: {err}")))?;

        // Synthetic registry C holding an Unlisted entry with higher seq (3) must be refused as Silent.
        let w_unlisted = make_world(
            41,
            "beacon",
            "beacon world",
            vec!["nav".to_owned()],
            3,
            Occupancy::HasRoom,
            Visibility::Unlisted,
            issued_at,
            BASE_NOW + late_ttl,
        )?;
        let list_c = SignedRegistryList {
            list: RegistryList {
                registry_key: registry_key(3),
                policy: "unlisted test".to_owned(),
                seq: 1,
                published_at: BASE_NOW - 10,
                entries: vec![RegistryEntry {
                    announcement: w_unlisted,
                    included_at: BASE_NOW - 30,
                    registry_seq: 1,
                }],
                tombstones: Vec::new(),
            },
            signature: [0u8; 64],
        };

        let lists = vec![list_a, list_b, list_c];

        // At BASE_NOW: B (seq 2) is shown; C (Unlisted seq 3) is Silent.
        let before = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(before.len(), 1);
        prop_assert_eq!(before[0].shown.announcement.announcement.seq, 2);
        prop_assert_eq!(&before[0].attribution[2], &(registry_key(3), Standing::Silent));

        // At BASE_NOW + early_ttl: B has expired (now >= expires_at), so A (seq 1) is shown and B is Silent.
        let at_expiry = attributed_search(&lists, "", None, BASE_NOW + early_ttl);
        prop_assert_eq!(at_expiry.len(), 1);
        prop_assert_eq!(at_expiry[0].shown.announcement.announcement.seq, 1);
        prop_assert_eq!(&at_expiry[0].attribution[1], &(registry_key(2), Standing::Silent));
        prop_assert_eq!(&at_expiry[0].attribution[2], &(registry_key(3), Standing::Silent));

        // At BASE_NOW + late_ttl: all live entries expired -> empty result.
        prop_assert!(attributed_search(&lists, "", None, BASE_NOW + late_ttl).is_empty());
    }

    #[test]
    fn prop_filters_match_only_shown_highest_seq_announcement(
        old_seq in 1u64..=100u64,
        delta in 1u64..=100u64,
    ) {
        let new_seq = old_seq + delta;
        let mut reg_a = make_registry(1)?;
        let mut reg_b = make_registry(2)?;

        let old_ann = make_world(
            51,
            "oldname",
            "legacy description",
            vec!["oldtag".to_owned()],
            old_seq,
            Occupancy::Full,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        let new_ann = make_world(
            51,
            "newname",
            "fresh description",
            vec!["newtag".to_owned()],
            new_seq,
            Occupancy::HasRoom,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;

        reg_a
            .include(old_ann, BASE_NOW - 50)
            .map_err(|err| TestCaseError::fail(format!("include a: {err}")))?;
        reg_b
            .include(new_ann, BASE_NOW - 40)
            .map_err(|err| TestCaseError::fail(format!("include b: {err}")))?;

        let lists = vec![
            reg_a
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish a: {err}")))?,
            reg_b
                .publish(BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("publish b: {err}")))?,
        ];

        // Stale name, stale tag, and stale occupancy must NOT match.
        prop_assert!(attributed_search(&lists, "oldname", None, BASE_NOW).is_empty());
        prop_assert!(attributed_search(&lists, "oldtag", None, BASE_NOW).is_empty());
        prop_assert!(attributed_search(&lists, "", Some(Occupancy::Full), BASE_NOW).is_empty());

        // Current name, tag, and occupancy DO match (case-insensitively with whitespace trimmed).
        prop_assert_eq!(attributed_search(&lists, "  NEWNAME ", None, BASE_NOW).len(), 1);
        prop_assert_eq!(attributed_search(&lists, "NEWTAG", None, BASE_NOW).len(), 1);
        prop_assert_eq!(
            attributed_search(&lists, "", Some(Occupancy::HasRoom), BASE_NOW).len(),
            1
        );
    }

    #[test]
    fn prop_fresh_search_excludes_stale_lists_and_row_freshness_saturates(
        short_life in 100u64..=200u64,
        long_life in 1_000u64..=5_000u64,
        past_offset in 1u64..=300u64,
        future_clock in 1u64..=300u64,
    ) {
        let mut reg_stale = make_registry(1)?;
        let mut reg_fresh = make_registry(2)?;

        let issued_at = BASE_NOW - 60;
        let ann_stale = make_world(
            61,
            "zephyr",
            "zephyr world",
            vec!["wind".to_owned()],
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            issued_at + short_life,
        )?;
        let ann_fresh = make_world(
            62,
            "aurora",
            "aurora world",
            vec!["sky".to_owned()],
            7,
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            issued_at + long_life,
        )?;

        reg_stale
            .include(ann_stale, BASE_NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("include stale: {err}")))?;
        reg_fresh
            .include(ann_fresh, BASE_NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("include fresh: {err}")))?;

        let published_at = BASE_NOW - 10;
        let lists = vec![
            reg_stale
                .publish(published_at)
                .map_err(|err| TestCaseError::fail(format!("publish stale: {err}")))?,
            reg_fresh
                .publish(published_at)
                .map_err(|err| TestCaseError::fail(format!("publish fresh: {err}")))?,
        ];

        // Pick a query time strictly past `reg_stale`'s staleness bound but well within `reg_fresh`'s bound.
        let query_now = published_at + short_life + past_offset.min(long_life - short_life - 100);
        let result = fresh_search(&lists, "", None, query_now);

        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, registry_key(2));
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.refused[0].list.registry_key, registry_key(1));

        // Refused list must not appear in row attribution; rows match `attributed_search` on served slice.
        prop_assert_eq!(&result.rows, &attributed_search(&lists[1..], "", None, query_now));
        if let Some(row) = result.rows.first() {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, registry_key(2));
            prop_assert_eq!(
                row.freshness(query_now),
                RowFreshness {
                    seq: 7,
                    issued_at,
                    age: query_now.saturating_sub(issued_at),
                }
            );
            prop_assert_eq!(row.freshness(issued_at.saturating_sub(future_clock)).age, 0);
        }
    }
}

#[test]
fn empty_list_staleness_bound_and_error_trait() {
    let empty_list = RegistryList {
        registry_key: registry_key(9),
        policy: "empty".to_owned(),
        seq: 0,
        published_at: BASE_NOW,
        entries: Vec::new(),
        tombstones: Vec::new(),
    };
    assert_eq!(staleness_bound(&empty_list), MAX_LIFETIME_SECONDS);

    let err = StaleList {
        list: ListFreshness {
            registry_key: registry_key(9),
            seq: 0,
            published_at: BASE_NOW,
            copy_age: MAX_LIFETIME_SECONDS + 1,
        },
        bound: MAX_LIFETIME_SECONDS,
    };
    let dyn_err: &dyn std::error::Error = &err;
    assert!(
        dyn_err
            .to_string()
            .contains("refusing to serve a stale copy")
    );
}
