//! Cross-module property-based integration tests for `talk_page`,
//! `related_links`, and `name_lens`.
//!
//! Validates:
//! - [`TalkPost`] signing, signature verification, canonical CBOR round-trips,
//!   [`BodyMaterial`] commitment parity, and same-author vs foreign-author
//!   `check_supersedes` enforcement.
//! - [`PathRef`] syntax invariants, [`RelatedLink`] CBOR value round-trips,
//!   [`canonical_links`] idempotence/deduplication, and [`resolve_link`]
//!   resolved-vs-dangling classification.
//! - [`LensEvidence`] insertion/lookup consistency across arbitrary candidate
//!   digests.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::name_lens::{CandidateEvidence, LensEvidence};
use id_store::related_links::{
    LinkResolution, LinkTarget, PathComparison, PathRef, RelatedLink, canonical_links,
    resolve_link,
};
use id_store::talk_page::{BodyMaterial, PostDraft, TalkPost};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TalkPost` must verify after signing, round-trip through canonical CBOR,
    /// match `BodyMaterial` commitments, and enforce same-author supersession.
    #[test]
    fn prop_talk_post_sign_verify_roundtrip_and_supersedes(
        object_id in prop::collection::vec(1u8..=250u8, 1..=32),
        body1 in "[a-zA-Z0-9 .,!?]{1,120}",
        body2 in "[a-zA-Z0-9 .,!?]{1,120}",
        t1 in 1u64..=1_000_000u64,
        dt in 1u64..=10_000u64,
        seed_a in 1u8..=100u8,
        seed_b in 101u8..=200u8,
    ) {
        let key_a = signing_key(seed_a);
        let key_b = signing_key(seed_b);

        let post1 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at: t1,
                body: body1.clone(),
            },
            &key_a,
        )
        .unwrap();
        prop_assert!(post1.verify().is_ok(), "assertion failed");

        let encoded = post1.canonical_bytes().unwrap();
        let decoded = TalkPost::from_canonical_bytes(&encoded).unwrap();
        prop_assert_eq!(decoded.post_id().unwrap(), post1.post_id().unwrap());
        prop_assert_eq!(decoded.object_id(), object_id.as_slice());
        prop_assert_eq!(decoded.body(), Some(body1.as_str()));

        let mat = post1.body_material().unwrap().unwrap();
        prop_assert_eq!(mat.commitment().unwrap(), post1.body_commitment());
        let mat_bytes = mat.canonical_bytes().unwrap();
        prop_assert_eq!(BodyMaterial::from_canonical_bytes(&mat_bytes).unwrap(), mat);

        let p1_id = post1.post_id().unwrap();
        let post2_same = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: t1.saturating_add(dt),
                body: body2.clone(),
            },
            &key_a,
        )
        .unwrap();
        prop_assert!(post2_same.check_supersedes(&post1).is_ok(), "assertion failed");

        let post2_other = TalkPost::sign(
            PostDraft {
                object_id,
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: t1.saturating_add(dt),
                body: body2,
            },
            &key_b,
        )
        .unwrap();
        prop_assert!(post2_other.check_supersedes(&post1).is_err(), "assertion failed");
    }

    /// `PathRef`, `RelatedLink`, `canonical_links`, and `resolve_link` must preserve
    /// round-trip fidelity, idempotent canonicalization, and dangling detection.
    #[test]
    fn prop_related_links_path_ref_canonical_and_resolution(
        seg1 in "[a-z0-9_-]{1,12}",
        seg2 in "[a-z0-9_-]{1,12}",
        present in any::<bool>(),
    ) {
        let valid_path = format!("{seg1}/{seg2}");
        let p = PathRef::new(&valid_path).unwrap();
        prop_assert_eq!(p.as_str(), valid_path.as_str());
        prop_assert!(p.same_target(&p, PathComparison::Exact), "assertion failed");
        prop_assert!(p.same_target(&p, PathComparison::Nfc), "assertion failed");

        // Leading slash and parent traversal must be rejected.
        prop_assert!(PathRef::new(&format!("/{seg1}")).is_err(), "assertion failed");
        prop_assert!(PathRef::new(&format!("{seg1}/../{seg2}")).is_err(), "assertion failed");

        let link = RelatedLink::new("references", LinkTarget::PathRef(p));
        let val = link.to_value();
        let roundtripped = RelatedLink::from_value(&val).unwrap();
        prop_assert_eq!(&roundtripped, &link);

        let dupes = vec![link.clone(), link.clone()];
        let canon1 = canonical_links(&dupes).unwrap();
        let canon2 = canonical_links(&canon1).unwrap();
        prop_assert_eq!(&canon1, &canon2);
        prop_assert_eq!(canon1.len(), 1);

        let resolution = resolve_link(&link, |_| present);
        prop_assert_eq!(resolution.is_dangling(), !present);
        match resolution {
            LinkResolution::Resolved { target } => prop_assert!(present && target == link.target, "assertion failed"),
            LinkResolution::Dangling { target } => prop_assert!(!present && target == link.target, "assertion failed"),
        }
    }

    /// `LensEvidence` must retain inserted entries keyed by candidate digest.
    #[test]
    fn prop_lens_evidence_insert_lookup(
        digests in prop::collection::vec(any::<[u8; 32]>(), 1..=10),
    ) {
        let mut evidence = LensEvidence::new();
        for d in &digests {
            evidence.insert(*d, CandidateEvidence::default());
        }
        for d in &digests {
            prop_assert!(evidence.get(d).is_some(), "assertion failed");
        }
    }
}
