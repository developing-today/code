//! Property-based tests for `id_store::location_index` canonical CBOR
//! assertions, signed tombstone verification/tamper rejection, enum token
//! codecs, and scope-index encode/decode round-trips
//! (Refs #10200, #10255, #9115, #9083, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationAssertion, LocationIndex, LocationIndexError, LocationState,
    LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,31}"
}

fn arb_r2_locator() -> impl Strategy<Value = TypedLocator> {
    ("[a-z0-9]{2,8}", "[a-z0-9]{2,8}", "[a-z0-9_-]{1,16}").prop_map(|(acct, bucket, leaf)| {
        TypedLocator::parse_tagged(&format!("r2/{acct}/{bucket}/dir/{leaf}.bin"))
            .expect("valid r2 tagged locator")
    })
}

fn arb_access_class() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn arb_tombstone_kind() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn enum_tokens_round_trip_and_reject_unknown_values(unknown in "[A-Z]{2,12}") {
        for class in [AccessClass::Public, AccessClass::Scope, AccessClass::StoredUnverified] {
            prop_assert_eq!(AccessClass::from_token(class.token()).expect("class"), class);
        }
        prop_assert!(AccessClass::from_token(&unknown).is_err());

        for state in [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ] {
            prop_assert_eq!(LocationState::from_token(state.token()).expect("state"), state);
        }
        prop_assert!(LocationState::from_token(&unknown).is_err());

        for kind in [TombstoneKind::Stale, TombstoneKind::Delete] {
            prop_assert_eq!(TombstoneKind::from_token(kind.token()).expect("kind"), kind);
        }
        prop_assert!(TombstoneKind::from_token(&unknown).is_err());
    }

    #[test]
    fn location_assertion_cbor_value_round_trips(
        digest in any::<[u8; 32]>(),
        occ in prop::option::of(arb_label()),
        src_ver in prop::option::of(arb_label()),
        locator in arb_r2_locator(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        observed_at in any::<u64>(),
        access_class in arb_access_class(),
        signer in arb_label(),
    ) {
        let assertion = LocationAssertion {
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            occurrence_ref: occ,
            source_version_ref: src_ver,
            locator,
            namespace_id,
            tenant_scope,
            observed_at,
            access_class,
            signer,
        };
        let value = assertion.to_value().expect("to_value");
        let decoded = LocationAssertion::from_value(&value).expect("from_value");
        prop_assert_eq!(decoded, assertion);
    }

    #[test]
    fn location_tombstone_sign_decode_verify_and_tamper_guards(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        locator in arb_r2_locator(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer_id in arb_label(),
        basis_generation in any::<u64>(),
        sequence in any::<u64>(),
        observed_at in any::<u64>(),
        kind in arb_tombstone_kind(),
        flip_idx in 0usize..64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let pub_bytes = signing_key.verifying_key().to_bytes();
        let body = TombstoneBodyV1 {
            basis_generation,
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator,
            namespace_id,
            observed_at,
            sequence,
            signer_id,
            key: pub_bytes,
            suite: "ed25519".to_owned(),
            tenant_scope,
        };

        let signed = LocationTombstoneV1::sign(body.clone(), &signing_key).expect("sign tombstone");
        signed.verify().expect("verify freshly signed tombstone");

        let bytes = signed.canonical_bytes().expect("canonical bytes");
        let decoded = LocationTombstoneV1::decode(&bytes).expect("decode canonical tombstone");
        prop_assert_eq!(&decoded, &signed);
        decoded.verify().expect("verify decoded tombstone");
        prop_assert_eq!(
            decoded.tombstone_id().expect("id decoded"),
            signed.tombstone_id().expect("id signed")
        );

        // Tampering with signature must fail strict verification.
        let mut tampered = decoded;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert!(matches!(tampered.verify(), Err(LocationIndexError::BadSignature)));

        // Signing with a different key must fail with KeyMismatch.
        let other_key = SigningKey::from_bytes(&other_key_bytes);
        if other_key.verifying_key().to_bytes() != pub_bytes {
            prop_assert!(matches!(
                LocationTombstoneV1::sign(body, &other_key),
                Err(LocationIndexError::KeyMismatch)
            ));
        }
    }

    #[test]
    fn empty_location_index_encode_decode_preserves_scope_and_cursor(
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
    ) {
        let index = LocationIndex::new(&namespace_id, &tenant_scope).expect("new index");
        prop_assert_eq!(index.namespace_id(), namespace_id.as_str());
        prop_assert_eq!(index.tenant_scope(), tenant_scope.as_str());
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.len(), 0);

        let encoded = index.encode().expect("encode");
        let decoded = LocationIndex::decode(&encoded).expect("decode");
        prop_assert_eq!(decoded.namespace_id(), index.namespace_id());
        prop_assert_eq!(decoded.tenant_scope(), index.tenant_scope());
        prop_assert_eq!(decoded.cursor(), index.cursor());
        prop_assert!(decoded.is_empty());
    }
}
