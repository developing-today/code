#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `program_gallery`,
//! `program_gallery_admission`, and `program_gallery_operator`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/program_gallery.rs`
//! - `pkgs/id/crates/id-worlds/src/program_gallery_admission.rs`
//! - `pkgs/id/crates/id-worlds/src/program_gallery_operator.rs`

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchQuery,
};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, ReasonClass,
};
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, MAX_TITLE_BYTES, OperatorError, OperatorOverlay, SignedCollection,
    check_author_key,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn make_bundle(seed: u8, name: &str, version: u64, payload: &[u8]) -> ProgramBundle {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let spec = ProgramSpec {
        name,
        version,
        licence: None,
        description: Some("proptest program"),
        categories: &["tools"],
        http_fetch_sources: &[],
        level: None,
    };
    match export(payload.to_vec(), spec, &key) {
        Ok(b) => b,
        Err(err) => {
            assert!(false, "bundle export failed: {err}");
            unreachable!()
        }
    }
}

proptest! {
    #[test]
    fn admission_config_accepts_valid_ed25519_keys_and_rejects_malformed(
        secret in any::<[u8; 32]>(),
        bad_key in "[A-Z0-9]{1,63}",
    ) {
        let sk = SigningKey::from_bytes(&secret);
        let vk_hex = to_lower_hex(&sk.verifying_key().to_bytes());

        let mut good_keys = BTreeSet::new();
        good_keys.insert(vk_hex.clone());
        let good_cfg = AdmissionConfig {
            posture: AdmissionPosture::Open,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: good_keys,
        };
        prop_assert!(good_cfg.validate().is_ok());
        prop_assert!(check_author_key(&vk_hex).is_ok());

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(bad_key.clone());
        let bad_cfg = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: bad_keys,
        };
        prop_assert!(matches!(bad_cfg.validate(), Err(AdmissionError::Data(_))));
        prop_assert_eq!(check_author_key(&bad_key), Err(OperatorError::AuthorKey));
    }

    #[test]
    fn signed_collection_roundtrips_and_rejects_tampering(
        secret in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{0,20}",
        title in "[A-Za-z0-9 _-]{1,40}",
        revision in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&secret);
        let signed = SignedCollection::sign(&name, &title, revision, Vec::new(), &sk);
        prop_assert!(signed.is_ok());
        if let Ok(mut signed) = signed {
            let verified = signed.verify();
            prop_assert!(verified.is_ok());
            if let Ok(col) = verified {
                prop_assert_eq!(col.name, name);
                prop_assert_eq!(col.title, title);
                prop_assert_eq!(col.revision, revision);
                prop_assert!(col.items.is_empty());
            }

            // Tampering with signature must fail verification.
            let mut sig_bytes = signed.signature.clone().into_bytes();
            if let Some(first) = sig_bytes.first_mut() {
                *first = if *first == b'0' { b'1' } else { b'0' };
            }
            if let Ok(tampered_sig) = String::from_utf8(sig_bytes) {
                signed.signature = tampered_sig;
                prop_assert_eq!(signed.verify(), Err(OperatorError::Signature));
            }
        }
    }

    #[test]
    fn operator_overlay_enforces_max_tags_and_hex_keys(
        key_bytes in any::<[u8; 32]>(),
        tag_count in 0usize..=(MAX_OPERATOR_TAGS + 4),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let tags: Vec<String> = (0..tag_count).map(|i| format!("tag-{i}")).collect();
        let mut programs = BTreeMap::new();
        programs.insert(key_hex, tags);
        let overlay = OperatorOverlay {
            programs,
            authors: BTreeMap::new(),
        };
        if tag_count <= MAX_OPERATOR_TAGS {
            prop_assert!(overlay.check().is_ok());
        } else {
            prop_assert!(matches!(overlay.check(), Err(OperatorError::Overlay(_))));
        }
    }

    #[test]
    fn gallery_search_enforces_max_query_bytes(
        extra in 1usize..64,
    ) {
        let gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let too_long = "a".repeat(MAX_QUERY_BYTES + extra);
        let res = gallery.search(&SearchQuery {
            text: too_long.clone(),
            category: None,
            limit: None,
        });
        prop_assert_eq!(res, Err(SearchError::QueryTooLong(too_long.len())));
    }
}

#[test]
fn reason_class_and_posture_wire_roundtrip_and_hyphen_compat() {
    for class in ReasonClass::ALL {
        let wire = class.as_str();
        assert_eq!(class.to_string(), wire);
        assert_eq!(ReasonClass::from_str(wire), Ok(class));
        assert_eq!(ReasonClass::from_str(&wire.replace('_', "-")), Ok(class));
        let json = serde_json::to_string(&class);
        assert!(json.is_ok());
        if let Ok(j) = json {
            let decoded: Result<ReasonClass, _> = serde_json::from_str(&j);
            assert_eq!(decoded.ok(), Some(class));
        }
    }
    assert!(ReasonClass::from_str("unknown_reason").is_err());

    for posture in [AdmissionPosture::Open, AdmissionPosture::Reviewed] {
        assert_eq!(AdmissionPosture::from_str(posture.as_str()), Ok(posture));
        let json = serde_json::to_string(&posture);
        assert!(json.is_ok());
        if let Ok(j) = json {
            let decoded: Result<AdmissionPosture, _> = serde_json::from_str(&j);
            assert_eq!(decoded.ok(), Some(posture));
        }
    }
    assert!(AdmissionPosture::from_str("closed").is_err());
}

#[test]
fn signed_collection_rejects_oversized_title_and_control_chars() {
    let sk = SigningKey::from_bytes(&[9u8; 32]);
    let oversized = "x".repeat(MAX_TITLE_BYTES + 1);
    assert!(matches!(
        SignedCollection::sign("featured", &oversized, 1, Vec::new(), &sk),
        Err(OperatorError::Collection(_))
    ));
    assert!(matches!(
        SignedCollection::sign("featured", "bad\ntitle", 1, Vec::new(), &sk),
        Err(OperatorError::Collection(_))
    ));
}

#[test]
fn gallery_open_and_reviewed_admission_lifecycle_invariants() {
    let b1 = make_bundle(11, "atlas-tool", 1, b"\0asm\x01\0\0\0 atlas-tool");
    let h1 = b1.identity().content_hash;

    // Open posture: publish -> listed -> remove -> unlisted -> reinstate -> listed.
    let mut open_gallery = Gallery::new(Registry::in_memory(AdmitAll));
    let published = open_gallery.publish(&b1.to_bytes());
    assert!(published.is_ok());
    assert!(open_gallery.lists(&h1));

    let removed = open_gallery.remove(
        &h1,
        ReasonClass::Spam,
        1_700_000_001,
        Some("spam".to_owned()),
    );
    assert!(removed.is_ok());
    if let Ok(entry) = removed {
        assert_eq!(entry.action, AdmissionAction::Removed);
        assert!(entry.hides());
    }
    assert!(!open_gallery.lists(&h1));
    assert!(open_gallery.unlisted_by(&h1).is_some());

    let reinstated = open_gallery.reinstate(&h1, 1_700_000_002, Some("appeal upheld".to_owned()));
    assert!(reinstated.is_ok());
    if let Ok(entry) = reinstated {
        assert_eq!(entry.action, AdmissionAction::Reinstated);
        assert!(!entry.hides());
    }
    assert!(open_gallery.lists(&h1));

    // Reviewed posture: publish -> pending & unlisted -> approve -> listed & not pending.
    let cfg = AdmissionConfig {
        posture: AdmissionPosture::Reviewed,
        response_hours: BTreeMap::new(),
        trusted_tombstone_keys: BTreeSet::new(),
    };
    let mut reviewed =
        Gallery::with_admission(Registry::in_memory(AdmitAll), Admission::with_config(cfg));
    assert!(reviewed.publish(&b1.to_bytes()).is_ok());
    assert!(!reviewed.lists(&h1));
    assert_eq!(reviewed.pending().len(), 1);

    assert!(reviewed.approve(&h1).is_ok());
    assert!(reviewed.lists(&h1));
    assert!(reviewed.pending().is_empty());

    let hits = reviewed.search(&SearchQuery {
        text: "atlas".to_owned(),
        category: Some("tools".to_owned()),
        limit: Some(MAX_SEARCH_RESULTS + 50),
    });
    assert!(hits.is_ok());
    if let Ok(list) = hits {
        assert_eq!(list.len(), 1);
        assert!(list.len() <= MAX_SEARCH_RESULTS);
    }
}
