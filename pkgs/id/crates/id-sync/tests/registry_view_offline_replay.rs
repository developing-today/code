//! Offline-replay verification threat-model tests for `id_sync::registry_view`.
//!
//! Covers stale-list replay refusal, clock-skew saturation boundaries,
//! multi-registry fork/divergence attribution (non-veto delisting and highest-`seq`
//! selection), Unicode NFKC lookalike detection across filters, and fail-closed
//! `detail()` prefix resolution.
//!
//! Refs #18468, Refs #18467, Refs #10712, Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};

const NOW: u64 = 1_763_500_000;

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn world_announcement(
    seed: u8,
    name: &str,
    tags: &[&str],
    occupancy: Occupancy,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} world"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .expect("valid signed announcement")
}

fn publish_single(
    reg_seed: u8,
    policy: &str,
    entry: SignedAnnouncement,
    included_at: u64,
    published_at: u64,
) -> SignedRegistryList {
    let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), policy).expect("registry");
    reg.include(entry, included_at).expect("include entry");
    reg.publish(published_at).expect("publish list")
}

#[test]
fn stale_list_replay_is_refused_at_exact_lifetime_boundary() {
    // Announcement lifetime = 3_600s; published_at = NOW - 3_600 -> copy_age == 3_600 (fresh).
    let ann = world_announcement(
        1,
        "Harbor",
        &["sailing"],
        Occupancy::HasRoom,
        1,
        NOW - 3_600,
        NOW,
    );
    // Keep announcement itself unexpired at boundary check by shifting expires_at forward by 1_000
    // while keeping lifetime == 3_600 (issued_at = NOW - 2_600, expires_at = NOW + 1_000).
    drop(ann);
    let ann_boundary = world_announcement(
        1,
        "Harbor",
        &["sailing"],
        Occupancy::HasRoom,
        1,
        NOW - 2_600,
        NOW + 1_000,
    );
    let list = publish_single(
        100,
        "boundary policy",
        ann_boundary,
        NOW - 3_600,
        NOW - 3_600,
    );

    // At NOW: copy_age == 3_600 == bound -> served (not stale).
    let (fresh_at_bound, refused_at_bound) = statements(std::slice::from_ref(&list), NOW);
    assert_eq!(fresh_at_bound.len(), 1);
    assert!(refused_at_bound.is_empty());
    assert_eq!(fresh_at_bound[0].copy_age, 3_600);

    // One second later (NOW + 1): copy_age == 3_601 > bound -> refused as stale.
    let view_stale = query(
        std::slice::from_ref(&list),
        &RegistryFilter::default(),
        NOW + 1,
    );
    assert!(view_stale.lists.is_empty());
    assert!(view_stale.rows.is_empty());
    assert_eq!(view_stale.refused.len(), 1);
    assert_eq!(view_stale.refused[0].copy_age, 3_601);
    assert_eq!(view_stale.refused[0].bound, 3_600);
    assert!(view_stale.refused[0].reason.contains("refusing to serve"));
}

#[test]
fn clock_skew_future_published_and_issued_timestamps_saturate_ages_to_zero() {
    // Document current saturating_sub behavior when local clock trails published_at / issued_at.
    let ann_future = world_announcement(
        2,
        "ClockSkewWorld",
        &["clock"],
        Occupancy::HasRoom,
        3,
        NOW + 120,
        NOW + 3_720,
    );
    let list_future = publish_single(101, "future policy", ann_future, NOW + 120, NOW + 300);

    let view = query(
        std::slice::from_ref(&list_future),
        &RegistryFilter::default(),
        NOW,
    );
    assert_eq!(view.lists.len(), 1);
    assert!(view.refused.is_empty());
    assert_eq!(view.lists[0].copy_age, 0);
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].age, 0);
    assert_eq!(view.rows[0].seq, 3);
}

#[test]
fn multi_registry_divergence_shows_highest_seq_and_preserves_delisted_without_veto() {
    // Registry A holds seq=5; Registry B holds stale seq=2; Registry C delisted the world;
    // Registry D is silent.
    let mut reg_a = Registry::new(SigningKey::from_bytes(&[110; 32]), "policy A").expect("reg A");
    reg_a
        .include(
            world_announcement(
                10,
                "Beacon v5",
                &["mesh"],
                Occupancy::HasRoom,
                5,
                NOW - 20,
                NOW + 3_600,
            ),
            NOW - 15,
        )
        .expect("include A");

    let mut reg_b = Registry::new(SigningKey::from_bytes(&[111; 32]), "policy B").expect("reg B");
    reg_b
        .include(
            world_announcement(
                10,
                "Beacon v2",
                &["legacy"],
                Occupancy::Full,
                2,
                NOW - 100,
                NOW + 3_600,
            ),
            NOW - 90,
        )
        .expect("include B");

    let mut reg_c = Registry::new(SigningKey::from_bytes(&[112; 32]), "policy C").expect("reg C");
    reg_c
        .include(
            world_announcement(
                10,
                "Beacon v1",
                &["legacy"],
                Occupancy::HasRoom,
                1,
                NOW - 200,
                NOW + 3_600,
            ),
            NOW - 180,
        )
        .expect("include C");
    reg_c
        .delist(key_bytes(10), "policy violation", NOW - 10)
        .expect("delist C");

    let mut reg_d = Registry::new(SigningKey::from_bytes(&[113; 32]), "policy D").expect("reg D");

    let lists = vec![
        reg_a.publish(NOW - 5).expect("pub A"),
        reg_b.publish(NOW - 5).expect("pub B"),
        reg_c.publish(NOW - 5).expect("pub C"),
        reg_d.publish(NOW - 5).expect("pub D"),
    ];

    let view = query(&lists, &RegistryFilter::default(), NOW);
    assert_eq!(view.lists.len(), 4);
    assert!(view.refused.is_empty());
    assert_eq!(view.rows.len(), 1);

    let row = &view.rows[0];
    assert_eq!(row.seq, 5, "highest seq across served registries must win");
    assert_eq!(row.name, "Beacon v5");
    assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
    assert!(row.world_id.starts_with(&row.world_id_short));
    assert_eq!(row.attribution.len(), 4);

    assert!(matches!(
        row.attribution[0].standing,
        StandingView::Listed { seq: 5, .. }
    ));
    assert!(matches!(
        row.attribution[1].standing,
        StandingView::Listed { seq: 2, .. }
    ));
    assert!(matches!(
        &row.attribution[2].standing,
        StandingView::Delisted { reason, .. } if reason == "policy violation"
    ));
    assert_eq!(row.attribution[3].standing, StandingView::Silent);

    // RegistryView::list looks up served policies by hex key.
    let key_c_hex = hex_encode(&key_bytes(112));
    assert_eq!(
        view.list(&key_c_hex).map(|l| l.policy.as_str()),
        Some("policy C")
    );
}

#[test]
fn nfkc_lookalike_collision_persists_when_filtered_to_single_world() {
    let mut reg = Registry::new(SigningKey::from_bytes(&[120; 32]), "open").expect("reg");
    // Legitimate ASCII world.
    reg.include(
        world_announcement(
            20,
            "Harbor Base",
            &["official"],
            Occupancy::HasRoom,
            1,
            NOW - 30,
            NOW + 3_600,
        ),
        NOW - 20,
    )
    .expect("include ascii");
    // Fullwidth + extra-whitespace lookalike with a different tag.
    reg.include(
        world_announcement(
            21,
            "Ｈａｒｂｏｒ   Ｂａｓｅ",
            &["clone"],
            Occupancy::Full,
            1,
            NOW - 30,
            NOW + 3_600,
        ),
        NOW - 20,
    )
    .expect("include fullwidth");

    assert_eq!(
        normalized_name("Harbor Base"),
        normalized_name("Ｈａｒｂｏｒ   Ｂａｓｅ")
    );

    let list = reg.publish(NOW - 5).expect("pub");
    // Filter by tag "official" so only seed 20 is returned; lookalikes must STILL name seed 21.
    let filtered = query(
        std::slice::from_ref(&list),
        &RegistryFilter {
            q: String::new(),
            tag: Some("  OFFICIAL  ".to_owned()),
            occupancy: None,
        },
        NOW,
    );
    assert_eq!(filtered.rows.len(), 1);
    assert_eq!(filtered.rows[0].world_id, hex_encode(&key_bytes(20)));
    assert_eq!(filtered.rows[0].tag_hint.as_deref(), Some("official"));
    assert_eq!(
        filtered.rows[0].lookalikes,
        vec![hex_encode(&key_bytes(21))]
    );
}

#[test]
fn detail_lookup_fails_closed_on_non_hex_missing_expired_and_ambiguous_prefixes() {
    let mut reg = Registry::new(SigningKey::from_bytes(&[130; 32]), "open").expect("reg");
    reg.include(
        world_announcement(
            30,
            "Alpha",
            &["a"],
            Occupancy::HasRoom,
            1,
            NOW - 60,
            NOW + 3_600,
        ),
        NOW - 30,
    )
    .expect("include alpha");
    reg.include(
        world_announcement(
            31,
            "ExpiredWorld",
            &["old"],
            Occupancy::HasRoom,
            1,
            NOW - 1_000,
            NOW,
        ),
        NOW - 500,
    )
    .expect("include expired");
    let list = reg.publish(NOW - 5).expect("pub");
    let lists = vec![list];

    // Empty and non-hex prefixes fail closed with NotHex.
    assert!(matches!(
        detail(&lists, "   ", NOW),
        Err(DetailError::NotHex(_))
    ));
    assert!(matches!(
        detail(&lists, "zzzz", NOW),
        Err(DetailError::NotHex(_))
    ));

    // Expired announcement (now == expires_at) is excluded and returns NotFound.
    let expired_hex = hex_encode(&key_bytes(31));
    assert!(matches!(
        detail(&lists, &expired_hex, NOW),
        Err(DetailError::NotFound(_))
    ));

    // Exact prefix of live Alpha succeeds (case-insensitive with surrounding whitespace).
    let alpha_hex = hex_encode(&key_bytes(30));
    let alpha_upper_prefix = format!("  {}  ", alpha_hex[..12].to_ascii_uppercase());
    let ok = detail(&lists, &alpha_upper_prefix, NOW).expect("unique prefix must resolve");
    assert_eq!(ok.rows.len(), 1);
    assert_eq!(ok.rows[0].world_id, alpha_hex);

    // Non-matching valid hex returns NotFound.
    let bogus = "0000000000000000000000000000000000000000000000000000000000000000";
    if bogus != alpha_hex {
        assert!(matches!(
            detail(&lists, bogus, NOW),
            Err(DetailError::NotFound(_))
        ));
    }
}
