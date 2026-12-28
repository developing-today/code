#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::location_index` (run 074239, Refs #4405, #20785).

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::SUITE_ED25519;
use id_store::location_index::{
    AccessClass, LocationAssertion, LocationIndex, LocationIndexError, LocationState,
    LocationTombstoneV1, MAX_LABEL_BYTES, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,31}"
}

fn arb_access_class() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn arb_location_state() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn arb_tombstone_kind() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

fn arb_typed_locator() -> impl Strategy<Value = TypedLocator> {
    prop_oneof![
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(acct, bucket, key)| {
            TypedLocator::parse_tagged(&format!("r2/{acct}/{bucket}/blob/{key}")).unwrap()
        }),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(host, key)| {
            TypedLocator::parse_tagged(&format!("laptop/{host}/data/{key}")).unwrap()
        }),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(acct, fid, slug)| {
            TypedLocator::parse_tagged(&format!(
                "drive/{acct}/{fid}/https://drive.google.com/file/d/{slug}"
            ))
            .unwrap()
        }),
    ]
}

fn arb_content_id() -> impl Strategy<Value = ContentId> {
    prop::collection::vec(any::<u8>(), 1..=64)
        .prop_map(|bytes| ContentId::of_bytes(HashProfile::RawBlake3_256, &bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enum_tokens_roundtrip_and_reject_unknown_tokens(
        class in arb_access_class(),
        state in arb_location_state(),
        kind in arb_tombstone_kind(),
        bad in "[a-z_]{1,24}"
            .prop_filter("must not match known tokens", |s| {
                !matches!(
                    s.as_str(),
                    "public" | "scope" | "stored_unverified" | "fresh" | "stale" | "deleted" | "unverified" | "delete"
                )
            }),
    ) {
        prop_assert_eq!(AccessClass::from_token(class.token()).unwrap(), class);
        prop_assert_eq!(LocationState::from_token(state.token()).unwrap(), state);
        prop_assert_eq!(TombstoneKind::from_token(kind.token()).unwrap(), kind);

        let err_c = AccessClass::from_token(&bad).unwrap_err();
        prop_assert_eq!(err_c.class(), "field");
        let err_s = LocationState::from_token(&bad).unwrap_err();
        prop_assert_eq!(err_s.class(), "field");
        let err_k = TombstoneKind::from_token(&bad).unwrap_err();
        prop_assert_eq!(err_k.class(), "field");
    }

    #[test]
    fn location_assertion_canonical_value_roundtrips(
        content_id in arb_content_id(),
        locator in arb_typed_locator(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer in arb_label(),
        observed_at in any::<u64>(),
        access_class in arb_access_class(),
        occurrence_ref in prop::option::of(arb_label()),
        source_version_ref in prop::option::of(arb_label()),
    ) {
        let assertion = LocationAssertion {
            content_id,
            occurrence_ref,
            source_version_ref,
            locator,
            namespace_id,
            tenant_scope,
            observed_at,
            access_class,
            signer,
        };
        let value = assertion.to_value().unwrap();
        let decoded = LocationAssertion::from_value(&value).unwrap();
        prop_assert_eq!(decoded, assertion);
    }

    #[test]
    fn tombstone_sign_encode_decode_verify_and_tamper_detection(
        secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        content_id in arb_content_id(),
        locator in arb_typed_locator(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer_id in arb_label(),
        kind in arb_tombstone_kind(),
        basis_generation in 0u64..1000,
        sequence in 0u64..1000,
        observed_at in any::<u64>(),
        flip_idx in 0usize..64,
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let body = TombstoneBodyV1 {
            basis_generation,
            content_id,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator,
            namespace_id,
            observed_at,
            sequence,
            signer_id,
            key: signing_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            tenant_scope,
        };

        let signed = LocationTombstoneV1::sign(body.clone(), &signing_key).unwrap();
        prop_assert!(signed.verify().is_ok());

        let bytes = signed.canonical_bytes().unwrap();
        let decoded = LocationTombstoneV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.tombstone_id().unwrap(), signed.tombstone_id().unwrap());

        let mut tampered = signed.clone();
        tampered.signature[flip_idx] ^= 0x01;
        let bad_sig = tampered.verify().unwrap_err();
        prop_assert_eq!(bad_sig.clone(), LocationIndexError::BadSignature);
        prop_assert_eq!(bad_sig.class(), "bad_signature");

        if other_secret != secret {
            let wrong_key = SigningKey::from_bytes(&other_secret);
            let mismatch = LocationTombstoneV1::sign(body, &wrong_key).unwrap_err();
            prop_assert_eq!(mismatch.clone(), LocationIndexError::KeyMismatch);
            prop_assert_eq!(mismatch.class(), "key_mismatch");
        }
    }

    #[test]
    fn empty_location_index_validates_scope_and_roundtrips(
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        overlong_extra in 1usize..=32,
    ) {
        let index = LocationIndex::new(&namespace_id, &tenant_scope).unwrap();
        prop_assert_eq!(index.namespace_id(), namespace_id.as_str());
        prop_assert_eq!(index.tenant_scope(), tenant_scope.as_str());
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.len(), 0);

        let encoded = index.encode().unwrap();
        let decoded = LocationIndex::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.namespace_id(), index.namespace_id());
        prop_assert_eq!(decoded.tenant_scope(), index.tenant_scope());
        prop_assert_eq!(decoded.cursor(), index.cursor());
        prop_assert!(decoded.is_empty());

        prop_assert_eq!(
            LocationIndex::new("", &tenant_scope).unwrap_err().class(),
            "field"
        );
        prop_assert_eq!(
            LocationIndex::new(&namespace_id, "").unwrap_err().class(),
            "field"
        );
        let too_long = "a".repeat(MAX_LABEL_BYTES + overlong_extra);
        prop_assert_eq!(
            LocationIndex::new(too_long, &tenant_scope).unwrap_err().class(),
            "field"
        );
    }
}
