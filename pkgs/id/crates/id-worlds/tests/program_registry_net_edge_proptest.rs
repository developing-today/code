//! Property-based edge-case tests for `id_worlds::program_registry_net` (#20785).

use std::sync::{Arc, RwLock};

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::Gallery;
use id_worlds::program_registry::AdmitAll;
use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError,
    RegistryProtocol, RegistryRequest, RegistryResponse, SharedGallery,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

proptest! {
    #[test]
    fn registry_protocol_constants_and_builder_debug(accept_publish in any::<bool>()) {
        prop_assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
        prop_assert_eq!(MAX_LIST_RECORDS, 100_000);
        prop_assert!(MAX_TOMBSTONES_PAGE > 0);
        prop_assert!(MAX_BUNDLE_FILE_BYTES > 8 * 1024);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let gallery = Gallery::open_dir(dir.path().to_path_buf(), AdmitAll)
            .map_err(|err| TestCaseError::fail(format!("open_dir failed: {err}")))?;
        let shared: SharedGallery = Arc::new(RwLock::new(gallery));
        let proto = if accept_publish {
            RegistryProtocol::new(shared).accepting_publish()
        } else {
            RegistryProtocol::new(shared)
        };
        let cloned = proto.clone();
        let dbg = format!("{cloned:?}");
        let needle = format!("accept_publish: {accept_publish}");
        prop_assert!(dbg.contains(&needle));
    }

    #[test]
    fn registry_request_serde_roundtrip_and_strict_fields(
        author in prop::option::of("[0-9a-f]{64}"),
        name in prop::option::of("[a-z][a-z0-9-]{0,16}"),
        content_hash in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        length in any::<u64>(),
        offset in prop::option::of(any::<u64>()),
        limit in prop::option::of(0_usize..=10_000),
    ) {
        let requests = [
            (
                "list",
                RegistryRequest::List {
                    author: author.clone(),
                    name: name.clone(),
                },
            ),
            (
                "fetch",
                RegistryRequest::Fetch {
                    content_hash: content_hash.clone(),
                },
            ),
            ("publish", RegistryRequest::Publish { length }),
            (
                "unpublish",
                RegistryRequest::Unpublish {
                    content_hash: content_hash.clone(),
                    signature,
                },
            ),
            (
                "tombstones",
                RegistryRequest::Tombstones { offset, limit },
            ),
        ];

        for (expected_op, req) in requests {
            let bytes = serde_json::to_vec(&req)
                .map_err(|err| TestCaseError::fail(format!("encode request failed: {err}")))?;
            let decoded: RegistryRequest = from_slice_without_duplicate_keys(&bytes)
                .map_err(|err| TestCaseError::fail(format!("decode request failed: {err}")))?;
            prop_assert_eq!(&decoded, &req);

            let mut val = serde_json::to_value(&req)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            prop_assert_eq!(val.get("op").and_then(|v| v.as_str()), Some(expected_op));

            // Injecting an unknown field must be rejected by deny_unknown_fields.
            if let Some(obj) = val.as_object_mut() {
                obj.insert("unexpected_extra".to_owned(), serde_json::json!(1));
            }
            let injected = serde_json::to_vec(&val)
                .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err}")))?;
            prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(&injected).is_err());
        }

        // Duplicate JSON keys must be rejected by json_unique parser.
        let dup_json = format!(
            r#"{{"op":"fetch","content_hash":"{content_hash}","content_hash":"{content_hash}"}}"#
        );
        prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(dup_json.as_bytes()).is_err());
    }

    #[test]
    fn registry_response_serde_roundtrip_and_strict_fields(
        count in any::<u64>(),
        length in any::<u64>(),
        total in prop::option::of(any::<u64>()),
        code in "[a-z_]{1,16}",
        message in "[A-Za-z0-9 ._-]{0,40}",
        listed in any::<bool>(),
        key_seed in any::<[u8; 32]>(),
        prog_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let bundle = export(
            format!("{prog_name} wasm").into_bytes(),
            ProgramSpec {
                name: &prog_name,
                version: 1,
                licence: None,
                description: Some("Proptest bundle."),
                categories: &["test"],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        )
        .map_err(|err| TestCaseError::fail(format!("bundle export failed: {err}")))?;
        let record = bundle.record();

        let responses = [
            ("records", RegistryResponse::Records { count }),
            ("bundle", RegistryResponse::Bundle { length }),
            (
                "published",
                RegistryResponse::Published {
                    record: record.clone(),
                    listed,
                },
            ),
            ("unpublished", RegistryResponse::Unpublished { record }),
            ("tombstones", RegistryResponse::Tombstones { count, total }),
            (
                "error",
                RegistryResponse::Error {
                    code: code.clone(),
                    message: message.clone(),
                },
            ),
        ];

        for (expected_status, resp) in responses {
            let bytes = serde_json::to_vec(&resp)
                .map_err(|err| TestCaseError::fail(format!("encode response failed: {err}")))?;
            let decoded: RegistryResponse = from_slice_without_duplicate_keys(&bytes)
                .map_err(|err| TestCaseError::fail(format!("decode response failed: {err}")))?;
            prop_assert_eq!(&decoded, &resp);

            let mut val = serde_json::to_value(&resp)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            prop_assert_eq!(
                val.get("status").and_then(|v| v.as_str()),
                Some(expected_status)
            );

            if let Some(obj) = val.as_object_mut() {
                obj.insert("injected".to_owned(), serde_json::json!(true));
            }
            let injected = serde_json::to_vec(&val)
                .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err}")))?;
            prop_assert!(from_slice_without_duplicate_keys::<RegistryResponse>(&injected).is_err());
        }

        // Duplicate JSON keys in response headers must be rejected.
        let dup_resp = format!(
            r#"{{"status":"error","code":"{code}","code":"{code}","message":"{message}"}}"#
        );
        prop_assert!(
            from_slice_without_duplicate_keys::<RegistryResponse>(dup_resp.as_bytes()).is_err()
        );
    }

    #[test]
    fn registry_net_error_display_and_transport_conversion(
        code in "[a-z_]{1,16}",
        message in "[A-Za-z0-9 _-]{1,32}",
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

        let transport: RegistryNetError = anyhow::anyhow!("{message}").into();
        prop_assert!(matches!(transport, RegistryNetError::Transport(_)));
        prop_assert!(transport.to_string().contains(&message));
    }
}
