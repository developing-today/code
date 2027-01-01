#![cfg(unix)]
//! Edge-case property-based tests for `id_worlds::host_control` (Refs #20785).

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use id_worlds::host::WakeMode;
use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, bind, parse_source, request, socket_path,
    try_request,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use tempfile::TempDir;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn wake_mode_strategy() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

fn control_request_strategy() -> impl Strategy<Value = ControlRequest> {
    prop_oneof![
        Just(ControlRequest::List),
        Just(ControlRequest::ReplicaList),
        ident_strategy().prop_map(|world| ControlRequest::Inspect { world }),
        (ident_strategy(), ident_strategy())
            .prop_map(|(world, actor)| ControlRequest::Start { world, actor }),
        (ident_strategy(), ident_strategy())
            .prop_map(|(world, actor)| ControlRequest::Stop { world, actor }),
        (ident_strategy(), ident_strategy())
            .prop_map(|(world, actor)| ControlRequest::Archive { world, actor }),
        (ident_strategy(), ident_strategy())
            .prop_map(|(world, actor)| ControlRequest::Restore { world, actor }),
        (ident_strategy(), ident_strategy())
            .prop_map(|(world, actor)| ControlRequest::Adopt { world, actor }),
        (ident_strategy(), any::<bool>())
            .prop_map(|(world, pinned)| ControlRequest::SetPinned { world, pinned }),
        (ident_strategy(), wake_mode_strategy())
            .prop_map(|(world, wake)| ControlRequest::SetWake { world, wake }),
        (ident_strategy(), prop::option::of(any::<u64>()))
            .prop_map(|(world, bytes)| ControlRequest::SetDiskLimit { world, bytes }),
        (ident_strategy(), ident_strategy()).prop_map(|(world, jurisdiction)| {
            ControlRequest::BindJurisdiction {
                world,
                jurisdiction,
            }
        }),
        (ident_strategy(), ident_strategy(), ident_strategy()).prop_map(
            |(world, region, shard)| ControlRequest::BindRegion {
                world,
                region,
                shard
            }
        ),
        prop::option::of(ident_strategy()).prop_map(|world| ControlRequest::Snapshots { world }),
        (
            ident_strategy(),
            prop::option::of(any::<u64>()),
            prop::option::of(any::<u64>())
        )
            .prop_map(|(name, writer_entries, writer_sequence)| {
                ControlRequest::ReplicaStatus {
                    name,
                    writer_entries,
                    writer_sequence,
                }
            }),
        ident_strategy().prop_map(|name| ControlRequest::ReplicaRemove { name }),
    ]
}

proptest! {
    #[test]
    fn parse_source_roundtrips_32_byte_hex_and_rejects_invalid_strings(
        raw in any::<[u8; 32]>(),
        bad_suffix in "[g-zG-Z!@#]{1,8}",
        short_len in 0_usize..64,
    ) {
        let hex = encode_hex(&raw);
        let parsed = parse_source(&hex).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(parsed, raw);

        // Truncated hex must fail.
        if let Some(prefix) = hex.get(..short_len) {
            prop_assert!(parse_source(prefix).is_err());
        }
        // Non-hex characters must fail.
        let mut corrupted = hex;
        corrupted.truncate(60);
        corrupted.push_str(&bad_suffix);
        prop_assert!(parse_source(&corrupted).is_err());
    }

    #[test]
    fn control_request_json_roundtrip_and_unknown_field_rejection(
        req in control_request_strategy(),
        extra_key in "extra_[a-z]{1,8}",
    ) {
        let serialized = serde_json::to_string(&req)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: ControlRequest = serde_json::from_str(&serialized)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&decoded, &req);

        // Injecting an unknown field must be rejected on both unit and struct variants.
        let mut value: Value = serde_json::from_str(&serialized)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(extra_key, Value::Bool(true));
        }
        let mutated = serde_json::to_string(&value)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(serde_json::from_str::<ControlRequest>(&mutated).is_err());
    }

    #[test]
    fn control_response_json_roundtrip_and_unknown_field_rejection(
        ok in any::<bool>(),
        err_msg in prop::option::of("[a-z0-9 _:-]{1,32}"),
        include_body in any::<bool>(),
        extra_key in "extra_[a-z]{1,8}",
    ) {
        let resp = ControlResponse {
            ok,
            error: err_msg,
            body: include_body.then(|| json!({ "ok": ok })),
        };
        let encoded = serde_json::to_string(&resp)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: ControlResponse = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&decoded, &resp);

        let mut value: Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(extra_key, Value::Null);
        }
        let mutated = serde_json::to_string(&value)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(serde_json::from_str::<ControlResponse>(&mutated).is_err());
    }

    #[test]
    fn socket_path_always_appends_control_socket_name(
        outer in ident_strategy(),
        inner in ident_strategy(),
    ) {
        let root = PathBuf::from("/tmp").join(&outer).join(&inner);
        let sock = socket_path(&root);
        prop_assert_eq!(sock.parent(), Some(root.as_path()));
        prop_assert_eq!(
            sock.file_name().and_then(|n| n.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
    }

    #[test]
    fn bind_enforces_0600_mode_and_refuses_non_socket_or_duplicate_listener(
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        rt.block_on(async move {
            // Non-socket regular file at host.sock must be refused.
            let blocked_dir = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
            let blocked_sock = socket_path(blocked_dir.path());
            std::fs::write(&blocked_sock, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(bind(blocked_dir.path()).is_err());

            // Fresh directory: try_request returns Ok(None), request returns Err,
            // bind succeeds with mode 0o600 and refuses a second live bind.
            let live_dir = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
            let none_resp = try_request(live_dir.path(), &ControlRequest::List)
                .await
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(none_resp.is_none());
            prop_assert!(request(live_dir.path(), &ControlRequest::List).await.is_err());

            let _listener = bind(live_dir.path())
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let meta = std::fs::metadata(socket_path(live_dir.path()))
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(meta.permissions().mode() & 0o777, 0o600);
            prop_assert!(bind(live_dir.path()).is_err());
            Ok(())
        })?;
    }
}
