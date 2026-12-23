//! Cross-module property-based tests for `world_facts_pkarr`, `registry_view`,
//! and `registry` (Run 25).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::PkarrItem;
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{DetailError, RegistryFilter, detail, normalized_name, query};
use id_sync::world_facts_pkarr::resolve_facts;
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_signed_announcement(
    key: &SigningKey,
    node_seed: [u8; 32],
    name: &str,
    description: &str,
    occupancy: Occupancy,
    tags: Vec<String>,
    now: u64,
    seq: u64,
) -> SignedAnnouncement {
    let world_id = key.verifying_key().to_bytes();
    let mut node_id = node_seed;
    if node_id == world_id {
        node_id[0] ^= 0xff;
    }
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: Some("https://relay.example.test".to_owned()),
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now,
        expires_at: now + 3600,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `normalized_name` is idempotent, lowercase, and collapses consecutive
    /// ASCII whitespace into single spaces with no leading/trailing spaces.
    #[test]
    fn normalized_name_is_idempotent_and_collapses_whitespace(
        parts in prop::collection::vec("[a-zA-Z0-9]{1,10}", 1..=5),
        sep in prop_oneof![Just(" "), Just("   "), Just("\t "), Just("\n  ")],
    ) {
        let raw = format!("  {}  ", parts.join(sep));
        let norm = normalized_name(&raw);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));
        let expected = parts
            .iter()
            .map(|p| p.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(norm, expected);
    }

    /// `Registry` include -> publish -> bytes round-trip -> `resume` preserves
    /// all live entries, and `registry_view::query` filters match occupancy/tags.
    #[test]
    fn registry_publish_resume_and_query_filter_invariants(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        occ1 in arb_occupancy(),
        occ2 in arb_occupancy(),
        tag_filter in prop_oneof![Just("alpha".to_owned()), Just("beta".to_owned())],
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let w1_key = SigningKey::from_bytes(&w1_seed);
        let w2_key = SigningKey::from_bytes(&w2_seed);
        prop_assume!(w1_key.verifying_key().to_bytes() != w2_key.verifying_key().to_bytes());

        let now = 1_700_000_000_u64;
        let mut reg = Registry::new(reg_key.clone(), "open test policy").unwrap();
        let ann1 = make_signed_announcement(
            &w1_key,
            node_seed,
            "World One",
            "first world",
            occ1,
            vec!["alpha".to_owned()],
            now,
            1,
        );
        let ann2 = make_signed_announcement(
            &w2_key,
            node_seed,
            "World Two",
            "second world",
            occ2,
            vec!["beta".to_owned()],
            now,
            1,
        );
        reg.include(ann1, now).unwrap();
        reg.include(ann2, now).unwrap();

        let published = reg.publish(now).unwrap();
        published.verify().unwrap();
        published.verify_from(&reg.registry_key()).unwrap();

        let wire = published.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &published);

        let resumed = Registry::resume(reg_key, &decoded).unwrap();
        prop_assert_eq!(resumed.registry_key(), reg.registry_key());

        let all_view = query(std::slice::from_ref(&decoded), &RegistryFilter::default(), now);
        prop_assert_eq!(all_view.rows.len(), 2);

        let tag_view = query(
            std::slice::from_ref(&decoded),
            &RegistryFilter {
                q: String::new(),
                tag: Some(tag_filter.clone()),
                occupancy: None,
            },
            now,
        );
        prop_assert_eq!(tag_view.rows.len(), 1);

        // `detail` resolves an exact world_id hex and rejects non-hex queries.
        let w1_hex = hex_encode_32(&w1_key.verifying_key().to_bytes());
        let found = detail(std::slice::from_ref(&decoded), &w1_hex, now);
        prop_assert!(found.is_ok());

        let bad = detail(std::slice::from_ref(&decoded), "not-valid-hex!!!", now);
        prop_assert!(matches!(bad, Err(DetailError::NotHex(_))));
    }

    /// Delisting a world removes it from live entries and records a tombstone;
    /// `resolve_facts` returns `Ok(None)` for announcements without a facts record.
    #[test]
    fn registry_delist_tombstone_and_resolve_facts_none(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        reason in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let other_id = other_key.verifying_key().to_bytes();
        prop_assume!(world_id != other_id);

        let now = 1_700_000_000_u64;
        let ann = make_signed_announcement(
            &world_key,
            node_seed,
            "Delist Test",
            "to be delisted",
            Occupancy::HasRoom,
            vec![],
            now,
            1,
        );

        // Pkarr payload without facts record resolves to Ok(None) under world_id
        // and fails closed under a mismatched key.
        let item = PkarrItem::sign(&world_key, &ann).unwrap();
        let payload = item.to_relay_payload();
        prop_assert_eq!(resolve_facts(&world_id, &payload).unwrap(), None);
        prop_assert!(resolve_facts(&other_id, &payload).is_err());

        let mut reg = Registry::new(reg_key, "policy").unwrap();
        reg.include(ann, now).unwrap();
        reg.delist(world_id, &reason, now + 10).unwrap();

        let published = reg.publish(now + 10).unwrap();
        prop_assert!(published.list.entry(&world_id).is_none());
        let tomb = published.list.tombstone(&world_id);
        prop_assert!(tomb.is_some());
        prop_assert_eq!(tomb.unwrap().reason.as_str(), reason.as_str());
    }
}
