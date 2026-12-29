//! Property-based tests for `id_worlds::program_registry_net` wire codecs,
//! strict duplicate-key and unknown-field rejection, error formatting, and
//! protocol constants (`Refs #20785`).

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_worlds::program_bundle::{BundleRecord, MAX_MANIFEST_BYTES, ProgramIdentity};
use id_worlds::program_gallery_admission::{
    AdmissionAction, MAX_TOMBSTONES_PAGE, ReasonClass, SignedProgramTombstone, TransparencyEntry,
};
use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, REGISTRY_ALPN, RegistryNetError, RegistryRequest,
    RegistryResponse,
};
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<u8>(), 32).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn hex128_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<u8>(), 64).prop_map(|bytes| {
        let mut out = String::with_capacity(128);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn safe_ascii_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,32}"
}

fn reason_class_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn admission_action_strategy() -> impl Strategy<Value = AdmissionAction> {
    prop_oneof![
        Just(AdmissionAction::Removed),
        Just(AdmissionAction::Refused),
        Just(AdmissionAction::Reinstated),
    ]
}

fn program_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        hex64_strategy(),
        safe_ascii_strategy(),
        any::<u64>(),
        hex64_strategy(),
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

fn bundle_record_strategy() -> impl Strategy<Value = BundleRecord> {
    (
        safe_ascii_strategy(),
        hex128_strategy(),
        proptest::option::of(hex128_strategy()),
    )
        .prop_map(
            |(manifest, bundle_signature, release_proof_signature)| BundleRecord {
                manifest,
                bundle_signature,
                release_proof_signature,
            },
        )
}

fn signed_tombstone_strategy() -> impl Strategy<Value = SignedProgramTombstone> {
    (safe_ascii_strategy(), hex128_strategy()).prop_map(|(tombstone, signature)| {
        SignedProgramTombstone {
            tombstone,
            signature,
        }
    })
}

fn transparency_entry_strategy() -> impl Strategy<Value = TransparencyEntry> {
    (
        1_u64..10_000_u64,
        any::<u64>(),
        admission_action_strategy(),
        program_identity_strategy(),
        reason_class_strategy(),
        proptest::option::of(1_u64..10_000_u64),
        proptest::option::of(safe_ascii_strategy()),
    )
        .prop_map(
            |(sequence, at, action, record, reason, reverses, note)| TransparencyEntry {
                sequence,
                at,
                action,
                record,
                reason,
                reverses,
                note,
            },
        )
}

fn registry_request_strategy() -> impl Strategy<Value = RegistryRequest> {
    prop_oneof![
        (
            proptest::option::of(hex64_strategy()),
            proptest::option::of(safe_ascii_strategy()),
        )
            .prop_map(|(author, name)| RegistryRequest::List { author, name }),
        hex64_strategy().prop_map(|content_hash| RegistryRequest::Fetch { content_hash }),
        any::<u64>().prop_map(|length| RegistryRequest::Publish { length }),
        (hex64_strategy(), hex128_strategy()).prop_map(|(content_hash, signature)| {
            RegistryRequest::Unpublish {
                content_hash,
                signature,
            }
        }),
        (
            proptest::option::of(any::<u64>()),
            proptest::option::of(0_usize..1_024_usize),
        )
            .prop_map(|(offset, limit)| RegistryRequest::Tombstones { offset, limit }),
        signed_tombstone_strategy()
            .prop_map(|tombstone| RegistryRequest::ApplyTombstone { tombstone }),
    ]
}

fn registry_response_strategy() -> impl Strategy<Value = RegistryResponse> {
    prop_oneof![
        any::<u64>().prop_map(|count| RegistryResponse::Records { count }),
        any::<u64>().prop_map(|length| RegistryResponse::Bundle { length }),
        (bundle_record_strategy(), any::<bool>())
            .prop_map(|(record, listed)| RegistryResponse::Published { record, listed }),
        bundle_record_strategy().prop_map(|record| RegistryResponse::Unpublished { record }),
        transparency_entry_strategy()
            .prop_map(|unlisted_by| RegistryResponse::Unlisted { unlisted_by }),
        (any::<u64>(), proptest::option::of(any::<u64>()))
            .prop_map(|(count, total)| RegistryResponse::Tombstones { count, total }),
        (signed_tombstone_strategy(), any::<bool>()).prop_map(|(tombstone, updated)| {
            RegistryResponse::TombstoneApplied { tombstone, updated }
        }),
        (safe_ascii_strategy(), safe_ascii_strategy())
            .prop_map(|(code, message)| RegistryResponse::Error { code, message }),
    ]
}

fn expected_request_op(req: &RegistryRequest) -> &'static str {
    match req {
        RegistryRequest::List { .. } => "list",
        RegistryRequest::Fetch { .. } => "fetch",
        RegistryRequest::Publish { .. } => "publish",
        RegistryRequest::Unpublish { .. } => "unpublish",
        RegistryRequest::Tombstones { .. } => "tombstones",
        RegistryRequest::ApplyTombstone { .. } => "apply_tombstone",
    }
}

fn expected_response_status(resp: &RegistryResponse) -> &'static str {
    match resp {
        RegistryResponse::Records { .. } => "records",
        RegistryResponse::Bundle { .. } => "bundle",
        RegistryResponse::Published { .. } => "published",
        RegistryResponse::Unpublished { .. } => "unpublished",
        RegistryResponse::Unlisted { .. } => "unlisted",
        RegistryResponse::Tombstones { .. } => "tombstones",
        RegistryResponse::TombstoneApplied { .. } => "tombstone_applied",
        RegistryResponse::Error { .. } => "error",
    }
}

#[test]
fn protocol_constants_match_documented_bounds() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert!(MAX_BUNDLE_FILE_BYTES > MAX_MANIFEST_BYTES);
    assert_eq!(MAX_LIST_RECORDS, 100_000);
    assert_eq!(MAX_TOMBSTONES_PAGE, 128);
}

proptest! {
    #[test]
    fn registry_request_round_trips_and_enforces_tag_and_optional_omission(
        req in registry_request_strategy(),
    ) {
        let Ok(bytes) = serde_json::to_vec(&req) else {
            return Err(TestCaseError::fail("failed to serialize RegistryRequest"));
        };
        let Ok(decoded): Result<RegistryRequest, _> =
            from_slice_without_duplicate_keys(&bytes)
        else {
            return Err(TestCaseError::fail("failed to decode RegistryRequest"));
        };
        prop_assert_eq!(&decoded, &req);

        let Ok(mut value): Result<serde_json::Value, _> = serde_json::from_slice(&bytes) else {
            return Err(TestCaseError::fail("failed to parse JSON value"));
        };
        let Some(obj) = value.as_object_mut() else {
            return Err(TestCaseError::fail("expected JSON object"));
        };
        prop_assert_eq!(
            obj.get("op").and_then(serde_json::Value::as_str),
            Some(expected_request_op(&req))
        );
        if let RegistryRequest::List { author, name } = &req {
            prop_assert_eq!(obj.contains_key("author"), author.is_some());
            prop_assert_eq!(obj.contains_key("name"), name.is_some());
        }
        if let RegistryRequest::Tombstones { offset, limit } = &req {
            prop_assert_eq!(obj.contains_key("offset"), offset.is_some());
            prop_assert_eq!(obj.contains_key("limit"), limit.is_some());
        }

        // Injecting an unknown field must fail under deny_unknown_fields.
        obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        let Ok(mutated) = serde_json::to_vec(&value) else {
            return Err(TestCaseError::fail("failed to serialize mutated object"));
        };
        let rejected: Result<RegistryRequest, _> = from_slice_without_duplicate_keys(&mutated);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn registry_response_round_trips_and_rejects_unknown_fields(
        resp in registry_response_strategy(),
    ) {
        let Ok(bytes) = serde_json::to_vec(&resp) else {
            return Err(TestCaseError::fail("failed to serialize RegistryResponse"));
        };
        let Ok(decoded): Result<RegistryResponse, _> =
            from_slice_without_duplicate_keys(&bytes)
        else {
            return Err(TestCaseError::fail("failed to decode RegistryResponse"));
        };
        prop_assert_eq!(&decoded, &resp);

        let Ok(mut value): Result<serde_json::Value, _> = serde_json::from_slice(&bytes) else {
            return Err(TestCaseError::fail("failed to parse JSON value"));
        };
        let Some(obj) = value.as_object_mut() else {
            return Err(TestCaseError::fail("expected JSON object"));
        };
        prop_assert_eq!(
            obj.get("status").and_then(serde_json::Value::as_str),
            Some(expected_response_status(&resp))
        );
        if let RegistryResponse::Tombstones { total, .. } = &resp {
            prop_assert_eq!(obj.contains_key("total"), total.is_some());
        }

        obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(1));
        let Ok(mutated) = serde_json::to_vec(&value) else {
            return Err(TestCaseError::fail("failed to serialize mutated response"));
        };
        let rejected: Result<RegistryResponse, _> = from_slice_without_duplicate_keys(&mutated);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn duplicate_json_keys_are_rejected_for_requests_and_responses(
        h1 in hex64_strategy(),
        h2 in hex64_strategy(),
        c1 in any::<u64>(),
        c2 in any::<u64>(),
    ) {
        let dup_req = format!(
            r#"{{"op":"fetch","content_hash":"{h1}","content_hash":"{h2}"}}"#
        );
        let req_res: Result<RegistryRequest, _> =
            from_slice_without_duplicate_keys(dup_req.as_bytes());
        prop_assert!(req_res.is_err());

        let dup_resp = format!(
            r#"{{"status":"records","count":{c1},"count":{c2}}}"#
        );
        let resp_res: Result<RegistryResponse, _> =
            from_slice_without_duplicate_keys(dup_resp.as_bytes());
        prop_assert!(resp_res.is_err());
    }

    #[test]
    fn registry_net_error_display_and_transport_conversion(
        code in safe_ascii_strategy(),
        message in safe_ascii_strategy(),
        detail in safe_ascii_strategy(),
        entry in transparency_entry_strategy(),
    ) {
        let refused = RegistryNetError::Refused {
            code: code.clone(),
            message: message.clone(),
        };
        let refused_str = refused.to_string();
        prop_assert!(refused_str.contains(&code));
        prop_assert!(refused_str.contains(&message));

        let invalid = RegistryNetError::Invalid(detail.clone());
        prop_assert!(invalid.to_string().contains(&detail));

        let unlisted = RegistryNetError::Unlisted(Box::new(entry.clone()));
        prop_assert!(unlisted.to_string().contains(&entry.record.content_hash));

        let transport: RegistryNetError = anyhow::anyhow!("{detail}").into();
        prop_assert!(matches!(transport, RegistryNetError::Transport(_)));
        prop_assert!(transport.to_string().contains(&detail));
    }
}
