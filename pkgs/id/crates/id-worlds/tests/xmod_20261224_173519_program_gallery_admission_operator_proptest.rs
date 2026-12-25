//! Cross-module property-based tests for `program_gallery`,
//! `program_gallery_admission`, and `program_gallery_operator`.
//!
//! Refs #20785.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture,
    ProgramTombstone, ReasonClass, SignedProgramTombstone, TombstoneRole, TombstoneSet,
};
use id_worlds::program_gallery_operator::{OperatorOverlay, SignedCollection};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry};
use proptest::prelude::*;

fn make_bundle(
    name: &str,
    version: u64,
    payload: Vec<u8>,
    categories: &[&str],
    author: &SigningKey,
) -> Result<ProgramBundle, TestCaseError> {
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("gallery audit bundle"),
            categories,
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop::sample::select(ReasonClass::ALL.to_vec())
}

fn slug_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_gallery_open_remove_reinstate_transparency_cycle(
        seed in any::<[u8; 32]>(),
        name in slug_strategy(),
        version in 1_u64..1_000,
        reason in reason_strategy(),
        at_remove in 100_u64..10_000,
        delta in 1_u64..500,
    ) {
        let author = SigningKey::from_bytes(&seed);
        let bundle = make_bundle(&name, version, b"open-gallery-payload".to_vec(), &["games"], &author)?;
        let hash = bundle.identity().content_hash;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _ = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(gallery.lists(&hash));

        let initial_hits = gallery
            .search(&SearchQuery {
                text: name.clone(),
                category: Some("games".to_owned()),
                limit: Some(10),
            })
            .map_err(|err| TestCaseError::fail(format!("initial search failed: {err}")))?;
        prop_assert_eq!(initial_hits.len(), 1);

        let removed = gallery
            .remove(&hash, reason, at_remove, Some("moderation audit".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("remove failed: {err}")))?;
        prop_assert_eq!(removed.action, AdmissionAction::Removed);
        prop_assert_eq!(removed.reason, reason);
        prop_assert!(removed.hides());
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_some());

        let hidden_hits = gallery
            .search(&SearchQuery {
                text: name.clone(),
                category: None,
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("hidden search failed: {err}")))?;
        prop_assert!(hidden_hits.is_empty());

        let reinstated = gallery
            .reinstate(&hash, at_remove.saturating_add(delta), Some("appeal upheld".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("reinstate failed: {err}")))?;
        prop_assert_eq!(reinstated.action, AdmissionAction::Reinstated);
        prop_assert_eq!(reinstated.reverses, Some(removed.sequence));
        prop_assert_eq!(reinstated.reason, reason);
        prop_assert!(!reinstated.hides());
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_none());

        let restored_hits = gallery
            .search(&SearchQuery {
                text: name,
                category: Some("games".to_owned()),
                limit: Some(10),
            })
            .map_err(|err| TestCaseError::fail(format!("restored search failed: {err}")))?;
        prop_assert_eq!(restored_hits.len(), 1);
    }

    #[test]
    fn prop_gallery_reviewed_posture_pending_approve_and_refuse(
        seed in any::<[u8; 32]>(),
        name_a in slug_strategy(),
        name_b in slug_strategy(),
        reason in reason_strategy(),
        at_ts in 100_u64..10_000,
    ) {
        prop_assume!(name_a != name_b);
        let author = SigningKey::from_bytes(&seed);
        let bundle_a = make_bundle(&name_a, 1, b"reviewed-a".to_vec(), &["tools"], &author)?;
        let bundle_b = make_bundle(&name_b, 1, b"reviewed-b".to_vec(), &["tools"], &author)?;
        let hash_a = bundle_a.identity().content_hash;
        let hash_b = bundle_b.identity().content_hash;

        let config = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::new(),
        };
        let mut gallery = Gallery::with_admission(
            Registry::in_memory(AdmitAll),
            Admission::with_config(config),
        );

        let _ = gallery
            .publish(&bundle_a.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish a failed: {err}")))?;
        let _ = gallery
            .publish(&bundle_b.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish b failed: {err}")))?;

        prop_assert!(!gallery.lists(&hash_a));
        prop_assert!(!gallery.lists(&hash_b));
        prop_assert_eq!(gallery.pending().len(), 2);

        let approved = gallery
            .approve(&hash_a)
            .map_err(|err| TestCaseError::fail(format!("approve a failed: {err}")))?;
        prop_assert!(approved.describes(&bundle_a));
        prop_assert!(gallery.lists(&hash_a));
        prop_assert_eq!(gallery.list(&ListQuery::default()).len(), 1);

        let refused = gallery
            .refuse(&hash_b, reason, at_ts, Some("declined".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("refuse b failed: {err}")))?;
        prop_assert_eq!(refused.action, AdmissionAction::Refused);
        prop_assert!(!gallery.lists(&hash_b));
        prop_assert!(gallery.pending().is_empty());
    }

    #[test]
    fn prop_tombstone_crdt_merge_commutativity_and_permanent_delisting(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name_a in slug_strategy(),
        name_b in slug_strategy(),
        reason in reason_strategy(),
        issued_at in 1_u64..1_000_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let author_a = SigningKey::from_bytes(&seed_a);
        let author_b = SigningKey::from_bytes(&seed_b);
        let bundle_a = make_bundle(&name_a, 1, b"tomb-a".to_vec(), &["misc"], &author_a)?;
        let bundle_b = make_bundle(&name_b, 1, b"tomb-b".to_vec(), &["misc"], &author_b)?;

        let id_a = bundle_a.identity();
        let id_b = bundle_b.identity();

        let ts_a = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: id_a.clone(),
                role: TombstoneRole::Author,
                issuer: id_a.author.clone(),
                seq: 1,
                issued_at,
                reason,
                note: Some("author takedown a".to_owned()),
            },
            &author_a,
        )
        .map_err(|err| TestCaseError::fail(format!("sign tombstone a failed: {err}")))?;
        let ts_b = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: id_b.clone(),
                role: TombstoneRole::Author,
                issuer: id_b.author.clone(),
                seq: 1,
                issued_at,
                reason,
                note: Some("author takedown b".to_owned()),
            },
            &author_b,
        )
        .map_err(|err| TestCaseError::fail(format!("sign tombstone b failed: {err}")))?;

        let trusted = BTreeSet::new();
        let mut set_ab = TombstoneSet::default();
        let _ = set_ab
            .apply(ts_a.clone(), &trusted)
            .map_err(|err| TestCaseError::fail(format!("apply a failed: {err}")))?;
        let _ = set_ab
            .apply(ts_b.clone(), &trusted)
            .map_err(|err| TestCaseError::fail(format!("apply b failed: {err}")))?;

        let mut set_ba = TombstoneSet::default();
        let _ = set_ba
            .apply(ts_b, &trusted)
            .map_err(|err| TestCaseError::fail(format!("apply b rev failed: {err}")))?;
        let _ = set_ba
            .apply(ts_a.clone(), &trusted)
            .map_err(|err| TestCaseError::fail(format!("apply a rev failed: {err}")))?;

        prop_assert_eq!(set_ab.entries_vec(), set_ba.entries_vec());
        let dup_added = set_ab
            .merge(&set_ba, &trusted)
            .map_err(|err| TestCaseError::fail(format!("idempotent merge failed: {err}")))?;
        prop_assert_eq!(dup_added, 0);
        prop_assert!(set_ab.check_install_allowed(&bundle_a).is_err());

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _ = gallery
            .publish(&bundle_a.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("gallery publish failed: {err}")))?;
        let applied = gallery
            .apply_tombstone(ts_a)
            .map_err(|err| TestCaseError::fail(format!("gallery apply_tombstone failed: {err}")))?;
        prop_assert!(applied);
        prop_assert!(gallery.is_identity_tombstoned(&id_a));
        prop_assert!(!gallery.lists(&id_a.content_hash));

        let reinstate_err = gallery.reinstate(&id_a.content_hash, issued_at.saturating_add(10), None);
        prop_assert!(matches!(reinstate_err, Err(AdmissionError::Tombstoned(_))), "expected Err(AdmissionError::Tombstoned)");
    }

    #[test]
    fn prop_signed_collection_and_operator_overlay_roundtrip(
        author_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        coll_name in slug_strategy(),
        tag in slug_strategy(),
        rev1 in 1_u64..1_000,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let operator = SigningKey::from_bytes(&op_seed);
        let bundle = make_bundle("featured-app", 1, b"featured".to_vec(), &["demos"], &author)?;
        let record = bundle.record();
        let hash = bundle.identity().content_hash;

        let signed_v1 = SignedCollection::sign(
            &coll_name,
            "Featured Selection",
            rev1,
            vec![bundle.identity()],
            &operator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign collection v1 failed: {err}")))?;
        let verified_v1 = signed_v1
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify collection v1 failed: {err}")))?;
        prop_assert_eq!(&verified_v1.name, &coll_name);
        prop_assert_eq!(verified_v1.revision, rev1);

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _ = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let inserted_v1 = gallery
            .feature(&signed_v1)
            .map_err(|err| TestCaseError::fail(format!("feature v1 failed: {err}")))?;
        prop_assert!(inserted_v1);

        let inserted_dup = gallery
            .feature(&signed_v1)
            .map_err(|err| TestCaseError::fail(format!("feature dup failed: {err}")))?;
        prop_assert!(!inserted_dup);

        let signed_v2 = SignedCollection::sign(
            &coll_name,
            "Featured Selection Updated",
            rev1.saturating_add(1),
            vec![bundle.identity()],
            &operator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign collection v2 failed: {err}")))?;
        let inserted_v2 = gallery
            .feature(&signed_v2)
            .map_err(|err| TestCaseError::fail(format!("feature v2 failed: {err}")))?;
        prop_assert!(inserted_v2);

        let mut overlay = OperatorOverlay::default();
        overlay.programs.insert(hash.clone(), vec![tag.clone()]);
        overlay
            .check()
            .map_err(|err| TestCaseError::fail(format!("overlay check failed: {err}")))?;
        gallery
            .set_overlay(overlay.clone())
            .map_err(|err| TestCaseError::fail(format!("set_overlay failed: {err}")))?;

        let tags_map = gallery.overlay().tags_for(&[record]);
        prop_assert_eq!(tags_map.get(&hash), Some(&vec![tag]));
    }

    #[test]
    fn prop_reason_class_and_admission_posture_string_roundtrip(
        reason in reason_strategy(),
        is_reviewed in any::<bool>(),
        extra_bytes in 1_usize..64,
    ) {
        let parsed_reason = ReasonClass::from_str(reason.as_str())
            .map_err(|err| TestCaseError::fail(format!("ReasonClass FromStr failed: {err}")))?;
        prop_assert_eq!(parsed_reason, reason);

        let posture = if is_reviewed {
            AdmissionPosture::Reviewed
        } else {
            AdmissionPosture::Open
        };
        let parsed_posture = AdmissionPosture::from_str(posture.as_str())
            .map_err(|err| TestCaseError::fail(format!("AdmissionPosture FromStr failed: {err}")))?;
        prop_assert_eq!(parsed_posture, posture);

        let index = SearchIndex::rebuild(Vec::new());
        let oversized = "a".repeat(MAX_QUERY_BYTES + extra_bytes);
        let res = index.search(&SearchQuery {
            text: oversized,
            category: None,
            limit: None,
        });
        prop_assert_eq!(res, Err(SearchError::QueryTooLong(MAX_QUERY_BYTES + extra_bytes)));
    }
}
