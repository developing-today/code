#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based audit suite for the federation registry pipeline
//! (`announcement` -> `registry` -> `registry_view`) in `id-sync`
//! (Crate Audit 1A, Run 0919, Refs #4406, #25105).
//!
//! Verifies end-to-end invariants across signing, registry publication,
//! mirroring (`Registry::import`), CBOR round-trips, staleness refusal
//! (`statements`), multi-registry attribution (`query`), conjunctive filtering
//! (`RegistryFilter`), collision-resistant lookalike detection (`normalized_name`),
//! and hex prefix resolution (`detail` / `DetailError`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_765_000_000;
const DAY: u64 = 24 * 60 * 60;

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn sign_world(
    seed: u8,
    name: &str,
    description: &str,
    occupancy: Occupancy,
    tags: Vec<String>,
    issued_at: u64,
    lifetime_secs: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + lifetime_secs,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).expect("valid announcement signs")
}

#[derive(Clone, Debug)]
struct WorldSpec {
    name: String,
    description: String,
    occupancy: Occupancy,
    tags: Vec<String>,
    in_a: bool,
    in_b: bool,
    delisted_in_b: bool,
}

fn world_spec_strategy() -> impl Strategy<Value = WorldSpec> {
    let name = prop::sample::select(vec![
        "Alpha Grove".to_owned(),
        "alpha   grove".to_owned(),
        "Beta Harbor".to_owned(),
        "Cedar Ridge".to_owned(),
        "Delta Commons".to_owned(),
        "Echo Plaza".to_owned(),
    ]);
    let description = prop::sample::select(vec![
        "open community space".to_owned(),
        "quiet study hall".to_owned(),
        "federated music lounge".to_owned(),
        "rust workshop".to_owned(),
    ]);
    let tags = prop::collection::vec(
        prop::sample::select(vec![
            "rust".to_owned(),
            "music".to_owned(),
            "study".to_owned(),
            "social".to_owned(),
        ]),
        0..=3,
    );
    (
        name,
        description,
        occupancy_strategy(),
        tags,
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(name, description, occupancy, tags, in_a, in_b, delisted_in_b)| WorldSpec {
                name,
                description,
                occupancy,
                tags,
                in_a,
                in_b,
                delisted_in_b,
            },
        )
}

proptest! {
    #[test]
    fn multi_registry_pipeline_preserves_attribution_short_ids_and_cbor_roundtrip(
        specs in prop::collection::vec(world_spec_strategy(), 1..=6),
        query_offset in 0u64..=3_600u64,
    ) {
        let mut reg_a = Registry::new(SigningKey::from_bytes(&[201u8; 32]), "open community list")
            .expect("reg_a");
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[202u8; 32]), "curated mirror")
            .expect("reg_b");

        let mut expected_live: BTreeSet<[u8; 32]> = BTreeSet::new();
        for (idx, spec) in specs.iter().enumerate() {
            let seed = u8::try_from(idx + 1).expect("bounded index");
            let signed = sign_world(
                seed,
                &spec.name,
                &spec.description,
                spec.occupancy,
                spec.tags.clone(),
                BASE_NOW,
                3 * DAY,
                1,
            );
            let world_id = signed.announcement.world_id;
            if spec.in_a {
                reg_a.include(signed.clone(), BASE_NOW).expect("include a");
                expected_live.insert(world_id);
            }
            if spec.delisted_in_b {
                reg_b
                    .delist(world_id, "policy mismatch", BASE_NOW)
                    .expect("delist b");
            } else if spec.in_b {
                reg_b.include(signed, BASE_NOW).expect("include b");
                expected_live.insert(world_id);
            }
        }

        let published_a = reg_a.publish(BASE_NOW).expect("publish a");
        let published_b = reg_b.publish(BASE_NOW).expect("publish b");
        prop_assert!(published_a.verify().is_ok());
        prop_assert!(published_b.verify().is_ok());

        // CBOR round-trip must preserve list equality and verification.
        let rt_a = SignedRegistryList::from_bytes(&published_a.to_bytes().expect("encode a"))
            .expect("decode a");
        let rt_b = SignedRegistryList::from_bytes(&published_b.to_bytes().expect("encode b"))
            .expect("decode b");
        prop_assert_eq!(&rt_a, &published_a);
        prop_assert_eq!(&rt_b, &published_b);
        prop_assert!(rt_a.verify().is_ok());
        prop_assert!(rt_b.verify().is_ok());

        let now = BASE_NOW + query_offset;
        let view = query(&[rt_a, rt_b], &RegistryFilter::default(), now);
        prop_assert_eq!(view.now, now);
        prop_assert_eq!(view.lists.len(), 2);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), expected_live.len());

        let key_a_hex = hex_encode_32(&reg_a.registry_key());
        let key_b_hex = hex_encode_32(&reg_b.registry_key());
        prop_assert!(view.list(&key_a_hex).is_some());
        prop_assert!(view.list(&key_b_hex).is_some());

        for row in &view.rows {
            prop_assert_eq!(row.world_id.len(), 64);
            prop_assert_eq!(row.world_id_short.as_str(), &row.world_id[..SHORT_ID_CHARS]);
            prop_assert_eq!(row.age, query_offset);
            prop_assert!(row.tag_hint.is_none());
            prop_assert_eq!(row.attribution.len(), 2);
            prop_assert_eq!(&row.attribution[0].registry_key, &key_a_hex);
            prop_assert_eq!(&row.attribution[1].registry_key, &key_b_hex);
            // At least one served registry must list each shown row.
            prop_assert!(
                matches!(row.attribution[0].standing, StandingView::Listed { .. })
                    || matches!(row.attribution[1].standing, StandingView::Listed { .. }),
                "expected at least one Listed standing per row"
            );
            // Lookalikes never include self.
            prop_assert!(!row.lookalikes.contains(&row.world_id));
        }
    }

    #[test]
    fn conjunctive_filters_are_monotone_and_preserve_global_lookalikes(
        q_choice in prop::sample::select(vec!["", "alpha", "  STUDY ", "lounge", "nonexistent"]),
        tag_choice in prop::sample::select(vec![None, Some("RUST"), Some("  music "), Some("   ")]),
        occ_choice in prop::option::of(occupancy_strategy()),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[210u8; 32]), "open").expect("reg");
        let w1 = sign_world(
            11,
            "Alpha Grove",
            "rust workshop",
            Occupancy::HasRoom,
            vec!["rust".to_owned()],
            BASE_NOW,
            2 * DAY,
            1,
        );
        let w2 = sign_world(
            12,
            "  alpha   GROVE ",
            "quiet study hall",
            Occupancy::Full,
            vec!["study".to_owned()],
            BASE_NOW,
            2 * DAY,
            1,
        );
        let w3 = sign_world(
            13,
            "Echo Plaza",
            "federated music lounge",
            Occupancy::NearFull,
            vec!["music".to_owned()],
            BASE_NOW,
            2 * DAY,
            1,
        );
        let w1_hex = hex_encode_32(&w1.announcement.world_id);
        let w2_hex = hex_encode_32(&w2.announcement.world_id);

        prop_assert_eq!(
            normalized_name(&w1.announcement.name),
            normalized_name(&w2.announcement.name)
        );

        reg.include(w1, BASE_NOW).expect("w1");
        reg.include(w2, BASE_NOW).expect("w2");
        reg.include(w3, BASE_NOW).expect("w3");
        let list = reg.publish(BASE_NOW).expect("publish");

        let all_view = query(std::slice::from_ref(&list), &RegistryFilter::default(), BASE_NOW + 10);
        let filter = RegistryFilter {
            q: q_choice.to_owned(),
            tag: tag_choice.map(str::to_owned),
            occupancy: occ_choice,
        };
        let filtered = query(&[list], &filter, BASE_NOW + 10);

        // Filtering is monotone: every filtered row is in the unfiltered set.
        let all_ids: BTreeSet<&str> = all_view.rows.iter().map(|r| r.world_id.as_str()).collect();
        for row in &filtered.rows {
            prop_assert!(all_ids.contains(row.world_id.as_str()));
            if let Some(wanted_occ) = occ_choice {
                prop_assert_eq!(row.occupancy, wanted_occ);
            }
            let expected_tag_hint = tag_choice
                .map(|t| t.trim().to_lowercase())
                .filter(|t| !t.is_empty());
            prop_assert_eq!(row.tag_hint.as_ref(), expected_tag_hint.as_ref());

            // Even when filtering hides w2, w1 still reports w2 as its lookalike (and vice versa).
            if row.world_id == w1_hex {
                prop_assert!(row.lookalikes.contains(&w2_hex));
            }
            if row.world_id == w2_hex {
                prop_assert!(row.lookalikes.contains(&w1_hex));
            }
        }
    }

    #[test]
    fn mirror_import_keeps_local_tombstones_and_ignores_source_tombstones(
        accept_all in any::<bool>(),
    ) {
        let mut src = Registry::new(SigningKey::from_bytes(&[220u8; 32]), "source").expect("src");
        let mut mirror = Registry::new(SigningKey::from_bytes(&[221u8; 32]), "mirror").expect("mirror");

        let w_shared = sign_world(21, "Shared World", "desc", Occupancy::HasRoom, vec![], BASE_NOW, 3 * DAY, 1);
        let w_delisted_local = sign_world(22, "Local Ban", "desc", Occupancy::HasRoom, vec![], BASE_NOW, 3 * DAY, 1);
        let w_delisted_src = sign_world(23, "Source Ban", "desc", Occupancy::HasRoom, vec![], BASE_NOW, 3 * DAY, 1);

        let id_shared = w_shared.announcement.world_id;
        let id_local_ban = w_delisted_local.announcement.world_id;
        let id_src_ban = w_delisted_src.announcement.world_id;

        src.include(w_shared, BASE_NOW).expect("src shared");
        src.include(w_delisted_local, BASE_NOW).expect("src local ban");
        src.delist(id_src_ban, "spam on source", BASE_NOW).expect("src delist");

        mirror
            .delist(id_local_ban, "blocked locally", BASE_NOW)
            .expect("mirror delist");
        mirror.include(w_delisted_src, BASE_NOW).expect("mirror keeps src-banned world");

        let src_list = src.publish(BASE_NOW).expect("publish src");
        let report = mirror
            .import(&src_list, Some(&src.registry_key()), BASE_NOW + 60, |_| accept_all)
            .expect("import");

        prop_assert_eq!(report.delisted_here, vec![id_local_ban]);
        prop_assert_eq!(report.source_tombstones, vec![id_src_ban]);
        if accept_all {
            prop_assert_eq!(report.included, vec![id_shared]);
            prop_assert!(report.declined.is_empty());
        } else {
            prop_assert!(report.included.is_empty());
            prop_assert_eq!(report.declined, vec![id_shared]);
        }

        let mirror_list = mirror.publish(BASE_NOW + 60).expect("publish mirror");
        let view = query(&[src_list, mirror_list], &RegistryFilter::default(), BASE_NOW + 120);

        // Source-banned world remains listed in mirror; locally-banned world remains delisted in mirror.
        let src_ban_row = view
            .rows
            .iter()
            .find(|r| r.world_id == hex_encode_32(&id_src_ban))
            .expect("src_ban still listed by mirror");
        prop_assert!(matches!(src_ban_row.attribution[0].standing, StandingView::Delisted { .. }), "expected source Delisted for src_ban");
        prop_assert!(matches!(src_ban_row.attribution[1].standing, StandingView::Listed { .. }), "expected mirror Listed for src_ban");

        let local_ban_row = view
            .rows
            .iter()
            .find(|r| r.world_id == hex_encode_32(&id_local_ban))
            .expect("local_ban still listed by source");
        prop_assert!(matches!(local_ban_row.attribution[0].standing, StandingView::Listed { .. }), "expected source Listed for local_ban");
        prop_assert!(matches!(local_ban_row.attribution[1].standing, StandingView::Delisted { .. }), "expected mirror Delisted for local_ban");
    }

    #[test]
    fn stale_list_is_refused_and_detail_handles_hex_and_lookup_errors(
        extra_stale_secs in 1u64..=10_000u64,
        bad_input in prop::sample::select(vec!["", "   ", "zzzz", "123g", "not-hex!"]),
    ) {
        let mut stale_reg = Registry::new(SigningKey::from_bytes(&[230u8; 32]), "stale").expect("stale");
        let mut fresh_reg = Registry::new(SigningKey::from_bytes(&[231u8; 32]), "fresh").expect("fresh");

        let w_stale = sign_world(31, "Old World", "desc", Occupancy::HasRoom, vec![], BASE_NOW, 3_600, 1);
        stale_reg.include(w_stale, BASE_NOW).expect("stale include");
        let stale_list = stale_reg.publish(BASE_NOW).expect("stale publish");

        // Advance past the stale list's maximum announcement lifetime (3_600s).
        let now = BASE_NOW + 3_600 + extra_stale_secs;
        let w_fresh = sign_world(32, "Fresh World", "desc", Occupancy::HasRoom, vec![], now, 2 * DAY, 1);
        let fresh_id_hex = hex_encode_32(&w_fresh.announcement.world_id);
        fresh_reg.include(w_fresh, now).expect("fresh include");
        let fresh_list = fresh_reg.publish(now).expect("fresh publish");

        let (served_lists, refused_lists) = statements(&[stale_list.clone(), fresh_list.clone()], now);
        prop_assert_eq!(served_lists.len(), 1);
        prop_assert_eq!(refused_lists.len(), 1);
        prop_assert_eq!(&served_lists[0].registry_key, &hex_encode_32(&fresh_reg.registry_key()));
        prop_assert_eq!(&refused_lists[0].registry_key, &hex_encode_32(&stale_reg.registry_key()));
        prop_assert!(refused_lists[0].copy_age > refused_lists[0].bound);
        prop_assert!(!refused_lists[0].reason.is_empty());

        let lists = [stale_list, fresh_list];
        // Invalid hex input is rejected with DetailError::NotHex.
        prop_assert!(matches!(detail(&lists, bad_input, now), Err(DetailError::NotHex(_))));

        // Full uppercase hex with surrounding whitespace resolves the fresh world uniquely.
        let padded_upper = format!("  {}  ", fresh_id_hex.to_uppercase());
        let found = detail(&lists, &padded_upper, now).expect("fresh world detail");
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(&found.rows[0].world_id, &fresh_id_hex);

        // Absent 64-char hex key returns DetailError::NotFound.
        let absent = if fresh_id_hex.starts_with('0') {
            "f".repeat(64)
        } else {
            "0".repeat(64)
        };
        prop_assert_eq!(detail(&lists, &absent, now), Err(DetailError::NotFound(absent)));
    }
}
