//! Cross-module property-based tests for `program_gallery_operator` and
//! `program_registry_pkarr` (#20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, MAX_TITLE_BYTES, OperatorData, OperatorError, OperatorOverlay,
    SignedCollection, check_author_key,
};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn arb_portable_tag() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,14}"
}

proptest! {
    #[test]
    fn signed_collection_roundtrip_tamper_and_monotonic_revision(
        op_seed in any::<[u8; 32]>(),
        author_bytes in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        col_name in arb_portable_tag(),
        title in "[a-zA-Z0-9 _.-]{0,60}",
        rev_low in 0_u64..1000_u64,
        rev_delta in 1_u64..1000_u64,
    ) {
        let operator = SigningKey::from_bytes(&op_seed);
        let item = ProgramIdentity {
            author: encode_hex(&SigningKey::from_bytes(&author_bytes).verifying_key().to_bytes()),
            name: "demo-app".to_owned(),
            version: 1,
            content_hash: encode_hex(&hash_bytes),
        };
        let rev_high = rev_low.saturating_add(rev_delta);

        let signed_high = SignedCollection::sign(&col_name, &title, rev_high, vec![item.clone()], &operator)
            .map_err(|e| TestCaseError::fail(format!("sign high failed: {e}")))?;
        let verified = signed_high
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify high failed: {e}")))?;
        prop_assert_eq!(&verified.name, &col_name);
        prop_assert_eq!(&verified.title, &title);
        prop_assert_eq!(verified.revision, rev_high);
        prop_assert_eq!(verified.items, vec![item.clone()]);

        // Tampered signature or document is refused.
        let mut bad_sig = signed_high.clone();
        bad_sig.signature = "00".repeat(64);
        prop_assert!(matches!(bad_sig.verify(), Err(OperatorError::Signature)));

        let mut bad_doc = signed_high.clone();
        bad_doc.collection.push(' ');
        prop_assert!(matches!(
            bad_doc.verify(),
            Err(OperatorError::Signature | OperatorError::Collection(_))
        ));

        // Invalid name, control-char title, or oversized title is refused.
        prop_assert!(matches!(
            SignedCollection::sign("Bad Name", &title, rev_high, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));
        prop_assert!(matches!(
            SignedCollection::sign(&col_name, "bad\ntitle", rev_high, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));
        let long_title = "x".repeat(MAX_TITLE_BYTES + 1);
        prop_assert!(matches!(
            SignedCollection::sign(&col_name, &long_title, rev_high, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));

        // OperatorData::insert_collection retains strictly higher revisions only.
        let signed_low = SignedCollection::sign(&col_name, &title, rev_low, vec![item.clone()], &operator)
            .map_err(|e| TestCaseError::fail(format!("sign low failed: {e}")))?;
        let signed_newer = SignedCollection::sign(&col_name, &title, rev_high.saturating_add(1), vec![item], &operator)
            .map_err(|e| TestCaseError::fail(format!("sign newer failed: {e}")))?;

        let mut data = OperatorData::default();
        let kept_high = data
            .insert_collection(signed_high.clone())
            .map_err(|e| TestCaseError::fail(format!("insert high failed: {e}")))?;
        prop_assert!(kept_high);

        let kept_low = data
            .insert_collection(signed_low)
            .map_err(|e| TestCaseError::fail(format!("insert low failed: {e}")))?;
        prop_assert!(!kept_low);

        let kept_dup = data
            .insert_collection(signed_high)
            .map_err(|e| TestCaseError::fail(format!("insert dup failed: {e}")))?;
        prop_assert!(!kept_dup);

        let kept_newer = data
            .insert_collection(signed_newer)
            .map_err(|e| TestCaseError::fail(format!("insert newer failed: {e}")))?;
        prop_assert!(kept_newer);
    }

    #[test]
    fn operator_overlay_validation_and_disk_roundtrip(
        prog_hash in any::<[u8; 32]>(),
        author_key in any::<[u8; 32]>(),
        prog_tags in prop::collection::vec(arb_portable_tag(), 0..=MAX_OPERATOR_TAGS),
        author_tags in prop::collection::vec(arb_portable_tag(), 0..=MAX_OPERATOR_TAGS),
    ) {
        let prog_hex = encode_hex(&prog_hash);
        let author_hex = encode_hex(&author_key);

        prop_assert!(check_author_key(&author_hex).is_ok());
        prop_assert!(matches!(check_author_key("not-hex"), Err(OperatorError::AuthorKey)));

        let mut overlay = OperatorOverlay::default();
        overlay.programs.insert(prog_hex.clone(), prog_tags);
        overlay.authors.insert(author_hex, author_tags);
        prop_assert!(overlay.check().is_ok());

        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        OperatorData::save_overlay(dir.path(), &overlay)
            .map_err(|e| TestCaseError::fail(format!("save_overlay failed: {e}")))?;
        let loaded = OperatorData::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("OperatorData::load failed: {e}")))?;
        prop_assert_eq!(loaded.overlay, overlay);

        // Too many tags or invalid tag is refused.
        let mut too_many = OperatorOverlay::default();
        too_many.programs.insert(
            prog_hex.clone(),
            (0..=MAX_OPERATOR_TAGS).map(|i| format!("t{i}")).collect(),
        );
        prop_assert!(matches!(too_many.check(), Err(OperatorError::Overlay(_))));

        let mut bad_tag = OperatorOverlay::default();
        bad_tag.programs.insert(prog_hex, vec!["Upper_Bad".to_owned()]);
        prop_assert!(matches!(bad_tag.check(), Err(OperatorError::Overlay(_))));
    }

    #[test]
    fn pkarr_pointer_encode_decode_roundtrip_and_separator_guards(
        author_bytes in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9._-]{1,32}",
        version in any::<u64>(),
    ) {
        let pointer = GalleryPkarrPointer {
            author: encode_hex(&SigningKey::from_bytes(&author_bytes).verifying_key().to_bytes()),
            name: name.clone(),
            version,
            content_hash: encode_hex(&hash_bytes),
        };
        let encoded = pointer
            .encode()
            .map_err(|e| TestCaseError::fail(format!("pointer encode failed: {e}")))?;
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);

        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|e| TestCaseError::fail(format!("pointer decode failed: {e}")))?;
        prop_assert_eq!(&decoded, &pointer);

        // Separator characters in name are refused.
        let mut semi = pointer.clone();
        semi.name = format!("{name};x");
        prop_assert!(semi.encode().is_err());

        let mut eq = pointer;
        eq.name = format!("{name}=x");
        prop_assert!(eq.encode().is_err());

        // Unknown fields and unsupported versions are refused.
        prop_assert!(GalleryPkarrPointer::decode(&format!("{encoded};extra=1")).is_err(), "assertion failed");
        prop_assert!(GalleryPkarrPointer::decode(&encoded.replacen("v=1;", "v=2;", 1)).is_err());
    }

    #[test]
    fn pkarr_sign_resolve_key_binding_and_check_fetched(
        author_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        names in prop::collection::btree_set("[a-z][a-z0-9-]{0,12}", 1..=3),
        version in 1_u64..1000_u64,
        timestamp_us in 1_u64..10_000_000_000_u64,
    ) {
        prop_assume!(author_seed != wrong_seed);

        let author = SigningKey::from_bytes(&author_seed);
        let wrong = SigningKey::from_bytes(&wrong_seed);
        let author_pub = author.verifying_key().to_bytes();
        let wrong_pub = wrong.verifying_key().to_bytes();

        let mut bundles = Vec::new();
        let mut pointers = Vec::new();
        for (idx, name) in names.iter().enumerate() {
            let payload = format!("payload-{name}-{idx}").into_bytes();
            let b = export(
                payload,
                ProgramSpec {
                    name,
                    version,
                    licence: None,
                    description: None,
                    categories: &[],
                    http_fetch_sources: &[],
                    level: None,
                },
                &author,
            )
            .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))?;
            pointers.push(GalleryPkarrPointer::from_manifest(b.manifest()));
            bundles.push(b);
        }

        // Empty list refused.
        prop_assert!(sign_pointers(&author, &[], timestamp_us).is_err());

        // Duplicate name refused.
        let dup_ptrs = vec![pointers[0].clone(), pointers[0].clone()];
        prop_assert!(sign_pointers(&author, &dup_ptrs, timestamp_us).is_err());

        // Sign & resolve roundtrip under matching author key.
        let item = sign_pointers(&author, &pointers, timestamp_us)
            .map_err(|e| TestCaseError::fail(format!("sign_pointers failed: {e}")))?;
        let (resolved_ts, resolved_ptrs) = resolve_pointers(&author_pub, &item.to_relay_payload())
            .map_err(|e| TestCaseError::fail(format!("resolve_pointers failed: {e}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(&resolved_ptrs, &pointers);

        // Resolving under a different verifying key fails.
        prop_assert!(resolve_pointers(&wrong_pub, &item.to_relay_payload()).is_err());

        // check_fetched succeeds for matching bundle and fails for a different version.
        prop_assert!(check_fetched(&pointers[0], &bundles[0]).is_ok());
        let other_bundle = export(
            b"other-payload".to_vec(),
            ProgramSpec {
                name: &pointers[0].name,
                version: version.saturating_add(1),
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .map_err(|e| TestCaseError::fail(format!("other export failed: {e}")))?;
        prop_assert!(check_fetched(&pointers[0], &other_bundle).is_err());
    }
}
