#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_worlds::program_registry_net`.
//!
//! Exercises wire-protocol constants, exhaustive JSON round-trips for all
//! `RegistryRequest` and `RegistryResponse` variants, `skip_serializing_if`
//! omission rules, strict `deny_unknown_fields` and duplicate-key rejection,
//! and `RegistryNetError` formatting/conversion invariants.

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_worlds::program_bundle::{BundleRecord, MAX_MANIFEST_BYTES, ProgramIdentity};
use id_worlds::program_gallery_admission::{
    AdmissionAction, ReasonClass, SignedProgramTombstone, TransparencyEntry,
};
use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError,
    RegistryRequest, RegistryResponse,
};
use proptest::prelude::*;

fn arb_hex_64() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for b in bytes {
            out.push(char::from(DIGITS[usize::from(b >> 4)]));
            out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
        }
        out
    })
}

fn arb_bundle_record() -> impl Strategy<Value = BundleRecord> {
    (
        "[a-zA-Z0-9_{}\":, .-]{1,64}",
        arb_hex_64(),
        prop::option::of(arb_hex_64()),
    )
        .prop_map(
            |(manifest, bundle_signature, release_proof_signature)| BundleRecord {
                manifest,
                bundle_signature,
                release_proof_signature,
            },
        )
}

fn arb_tombstone() -> impl Strategy<Value = SignedProgramTombstone> {
    ("[a-zA-Z0-9_{}\":, .-]{1,64}", arb_hex_64()).prop_map(|(tombstone, signature)| {
        SignedProgramTombstone {
            tombstone,
            signature,
        }
    })
}

fn arb_reason_class() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn arb_admission_action() -> impl Strategy<Value = AdmissionAction> {
    prop_oneof![
        Just(AdmissionAction::Removed),
        Just(AdmissionAction::Refused),
        Just(AdmissionAction::Reinstated),
    ]
}

fn arb_transparency_entry() -> impl Strategy<Value = TransparencyEntry> {
    (
        1u64..=10_000u64,
        any::<u64>(),
        arb_admission_action(),
        arb_hex_64(),
        "[a-z0-9-]{1,20}",
        1u64..=100u64,
        arb_hex_64(),
        arb_reason_class(),
        prop::option::of(1u64..=10_000u64),
        prop::option::of("[a-zA-Z0-9 .,-]{0,32}"),
    )
        .prop_map(
            |(
                sequence,
                at,
                action,
                author,
                name,
                version,
                content_hash,
                reason,
                reverses,
                note,
            )| {
                TransparencyEntry {
                    sequence,
                    at,
                    action,
                    record: ProgramIdentity {
                        author,
                        name,
                        version,
                        content_hash,
                    },
                    reason,
                    reverses,
                    note,
                }
            },
        )
}

fn arb_registry_request() -> impl Strategy<Value = RegistryRequest> {
    prop_oneof![
        (
            prop::option::of(arb_hex_64()),
            prop::option::of("[a-z0-9-]{1,24}")
        )
            .prop_map(|(author, name)| RegistryRequest::List { author, name }),
        arb_hex_64().prop_map(|content_hash| RegistryRequest::Fetch { content_hash }),
        any::<u64>().prop_map(|length| RegistryRequest::Publish { length }),
        (arb_hex_64(), arb_hex_64()).prop_map(|(content_hash, signature)| {
            RegistryRequest::Unpublish {
                content_hash,
                signature,
            }
        }),
        (
            prop::option::of(any::<u64>()),
            prop::option::of(0usize..=MAX_TOMBSTONES_PAGE * 2)
        )
            .prop_map(|(offset, limit)| RegistryRequest::Tombstones { offset, limit }),
        arb_tombstone().prop_map(|tombstone| RegistryRequest::ApplyTombstone { tombstone }),
    ]
}

fn arb_registry_response() -> impl Strategy<Value = RegistryResponse> {
    prop_oneof![
        any::<u64>().prop_map(|count| RegistryResponse::Records { count }),
        any::<u64>().prop_map(|length| RegistryResponse::Bundle { length }),
        (arb_bundle_record(), any::<bool>())
            .prop_map(|(record, listed)| RegistryResponse::Published { record, listed }),
        arb_bundle_record().prop_map(|record| RegistryResponse::Unpublished { record }),
        arb_transparency_entry().prop_map(|unlisted_by| RegistryResponse::Unlisted { unlisted_by }),
        (any::<u64>(), prop::option::of(any::<u64>()))
            .prop_map(|(count, total)| RegistryResponse::Tombstones { count, total }),
        (arb_tombstone(), any::<bool>()).prop_map(|(tombstone, updated)| {
            RegistryResponse::TombstoneApplied { tombstone, updated }
        }),
        ("[a-z_]{1,24}", "[a-zA-Z0-9 .:-]{0,48}")
            .prop_map(|(code, message)| RegistryResponse::Error { code, message }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn registry_request_roundtrips_json_and_rejects_unknown_and_duplicate_keys(
        req in arb_registry_request(),
        extra_key in "[a-z]{3,12}",
    ) {
        let bytes = serde_json::to_vec(&req).unwrap();
        let back: RegistryRequest = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(&back, &req);

        // Verify expected tag discriminator and optional field omission
        let mut val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let obj = val.as_object_mut().unwrap();
        let op = obj.get("op").and_then(serde_json::Value::as_str).unwrap().to_owned();
        match &req {
            RegistryRequest::List { author, name } => {
                prop_assert_eq!(op.as_str(), "list");
                prop_assert_eq!(obj.contains_key("author"), author.is_some());
                prop_assert_eq!(obj.contains_key("name"), name.is_some());
            }
            RegistryRequest::Fetch { .. } => prop_assert_eq!(op.as_str(), "fetch"),
            RegistryRequest::Publish { .. } => prop_assert_eq!(op.as_str(), "publish"),
            RegistryRequest::Unpublish { .. } => prop_assert_eq!(op.as_str(), "unpublish"),
            RegistryRequest::Tombstones { offset, limit } => {
                prop_assert_eq!(op.as_str(), "tombstones");
                prop_assert_eq!(obj.contains_key("offset"), offset.is_some());
                prop_assert_eq!(obj.contains_key("limit"), limit.is_some());
            }
            RegistryRequest::ApplyTombstone { .. } => {
                prop_assert_eq!(op.as_str(), "apply_tombstone");
            }
        }

        // Injecting any unknown field must fail deny_unknown_fields
        let unknown_field = format!("unexpected_{extra_key}");
        obj.insert(unknown_field, serde_json::Value::Bool(true));
        let mutated = serde_json::to_vec(&val).unwrap();
        prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(&mutated).is_err());

        // Duplicate `op` key must fail duplicate-key parser
        let json_str = std::str::from_utf8(&bytes).unwrap();
        let dup = format!("{{\"op\":\"{op}\",{}", &json_str[1..]);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(dup.as_bytes()).is_err());
    }

    #[test]
    fn registry_response_roundtrips_json_and_rejects_unknown_and_duplicate_keys(
        resp in arb_registry_response(),
        extra_key in "[a-z]{3,12}",
    ) {
        let bytes = serde_json::to_vec(&resp).unwrap();
        let back: RegistryResponse = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(&back, &resp);

        let mut val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let obj = val.as_object_mut().unwrap();
        let status = obj
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap()
            .to_owned();
        match &resp {
            RegistryResponse::Records { .. } => prop_assert_eq!(status.as_str(), "records"),
            RegistryResponse::Bundle { .. } => prop_assert_eq!(status.as_str(), "bundle"),
            RegistryResponse::Published { .. } => prop_assert_eq!(status.as_str(), "published"),
            RegistryResponse::Unpublished { .. } => prop_assert_eq!(status.as_str(), "unpublished"),
            RegistryResponse::Unlisted { .. } => prop_assert_eq!(status.as_str(), "unlisted"),
            RegistryResponse::Tombstones { total, .. } => {
                prop_assert_eq!(status.as_str(), "tombstones");
                prop_assert_eq!(obj.contains_key("total"), total.is_some());
            }
            RegistryResponse::TombstoneApplied { .. } => {
                prop_assert_eq!(status.as_str(), "tombstone_applied");
            }
            RegistryResponse::Error { .. } => prop_assert_eq!(status.as_str(), "error"),
        }

        let unknown_field = format!("unexpected_{extra_key}");
        obj.insert(unknown_field, serde_json::Value::Null);
        let mutated = serde_json::to_vec(&val).unwrap();
        prop_assert!(from_slice_without_duplicate_keys::<RegistryResponse>(&mutated).is_err());

        let json_str = std::str::from_utf8(&bytes).unwrap();
        let dup = format!("{{\"status\":\"{status}\",{}", &json_str[1..]);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryResponse>(dup.as_bytes()).is_err());
    }

    #[test]
    fn registry_net_error_display_preserves_context(
        code in "[a-z_]{1,20}",
        message in "[a-zA-Z0-9 .:-]{1,40}",
        entry in arb_transparency_entry(),
    ) {
        let refused = RegistryNetError::Refused {
            code: code.clone(),
            message: message.clone(),
        };
        let refused_str = refused.to_string();
        prop_assert!(refused_str.contains(&code));
        prop_assert!(refused_str.contains(&message));

        let invalid = RegistryNetError::Invalid(message.clone());
        prop_assert!(invalid.to_string().contains(&message));

        let unlisted_hash = entry.record.content_hash.clone();
        let unlisted = RegistryNetError::Unlisted(Box::new(entry));
        prop_assert!(unlisted.to_string().contains(&unlisted_hash));

        let transport: RegistryNetError = anyhow::anyhow!("{message}").into();
        prop_assert!(transport.to_string().contains(&message));
    }
}

#[test]
fn registry_net_constants_match_limits() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert_eq!(MAX_LIST_RECORDS, 100_000);
    assert_eq!(
        MAX_BUNDLE_FILE_BYTES,
        id_caps::world_limits::MAX_WORLD_MODULE_BYTES + MAX_MANIFEST_BYTES + 8 * 1024
    );
    assert!(MAX_TOMBSTONES_PAGE > 0);
}
