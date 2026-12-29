#![cfg(unix)]
//! Property-based tests for `host_control` request/response/source-key contracts
//! and `node_control` dispatch invariants.

use std::path::PathBuf;
use std::sync::Arc;

use id_worlds::host::{HostLifecycle, WakeMode};
use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use id_worlds::node_control::NodeControl;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

fn to_hex_32(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}"
}

fn arb_control_request() -> impl Strategy<Value = ControlRequest> {
    prop_oneof![
        Just(ControlRequest::List),
        arb_slug().prop_map(|world| ControlRequest::Inspect { world }),
        (arb_slug(), arb_slug()).prop_map(|(world, actor)| ControlRequest::Start { world, actor }),
        (arb_slug(), arb_slug()).prop_map(|(world, actor)| ControlRequest::Stop { world, actor }),
        (arb_slug(), arb_slug())
            .prop_map(|(world, actor)| ControlRequest::Archive { world, actor }),
        (arb_slug(), arb_slug())
            .prop_map(|(world, actor)| ControlRequest::Restore { world, actor }),
        (arb_slug(), arb_slug()).prop_map(|(world, actor)| ControlRequest::Adopt { world, actor }),
        (arb_slug(), any::<bool>())
            .prop_map(|(world, pinned)| ControlRequest::SetPinned { world, pinned }),
        (arb_slug(), arb_wake_mode())
            .prop_map(|(world, wake)| ControlRequest::SetWake { world, wake }),
        proptest::option::of(arb_slug()).prop_map(|world| ControlRequest::SetSnapshots {
            world,
            policy: None,
        }),
        proptest::option::of(arb_slug()).prop_map(|world| ControlRequest::Snapshots { world }),
        (arb_slug(), proptest::option::of(any::<u64>()))
            .prop_map(|(world, bytes)| ControlRequest::SetDiskLimit { world, bytes }),
        (arb_slug(), arb_slug()).prop_map(|(world, jurisdiction)| {
            ControlRequest::BindJurisdiction {
                world,
                jurisdiction,
            }
        }),
        (arb_slug(), arb_slug(), arb_slug()).prop_map(|(world, region, shard)| {
            ControlRequest::BindRegion {
                world,
                region,
                shard,
            }
        }),
        (arb_slug(), arb_slug()).prop_map(|(world, file)| ControlRequest::Export {
            world,
            path: PathBuf::from(format!("/tmp/{file}.exp")),
        }),
        (arb_slug(), any::<[u8; 32]>(), arb_slug()).prop_map(|(file, key, actor)| {
            ControlRequest::Import {
                path: PathBuf::from(format!("/tmp/{file}.exp")),
                source: to_hex_32(&key),
                actor,
            }
        }),
        (arb_slug(), arb_slug(), arb_slug()).prop_map(|(world, file, actor)| {
            ControlRequest::MigrateOut {
                world,
                path: PathBuf::from(format!("/tmp/{file}.exp")),
                actor,
            }
        }),
        (arb_slug(), arb_slug())
            .prop_map(|(world, actor)| ControlRequest::AbortMigration { world, actor }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_parse_source_hex_roundtrip_and_malformed_rejection(
        key_bytes in any::<[u8; 32]>(),
        bad_len in 0_usize..63_usize,
    ) {
        let hex = to_hex_32(&key_bytes);
        let parsed = parse_source(&hex)
            .map_err(|e| TestCaseError::fail(format!("valid 64-hex source failed: {e:#}")))?;
        prop_assert_eq!(parsed, key_bytes);

        let truncated = &hex[..bad_len];
        prop_assert!(parse_source(truncated).is_err());

        let too_long = format!("{hex}00");
        prop_assert!(parse_source(&too_long).is_err());

        let non_hex = format!("g{}", &hex[1..]);
        prop_assert!(parse_source(&non_hex).is_err());
    }

    #[test]
    fn prop_socket_path_appends_control_socket_name(
        seg_a in arb_slug(),
        seg_b in arb_slug(),
    ) {
        let root = PathBuf::from("/var/lib").join(seg_a).join(seg_b);
        let sock = socket_path(&root);
        prop_assert_eq!(
            sock.file_name().and_then(|n| n.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
        prop_assert_eq!(sock.parent(), Some(root.as_path()));
    }

    #[test]
    fn prop_control_request_and_response_json_line_roundtrip(
        req in arb_control_request(),
        ok in any::<bool>(),
        err_msg in proptest::option::of("[a-z0-9 :_-]{1,32}"),
    ) {
        let line = serde_json::to_string(&req)
            .map_err(|e| TestCaseError::fail(format!("request serialize failed: {e}")))?;
        prop_assert!(!line.contains('\n'));
        prop_assert!(line.contains("\"op\":"));

        let decoded: ControlRequest = serde_json::from_str(&line)
            .map_err(|e| TestCaseError::fail(format!("request deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, req);

        let resp = ControlResponse {
            ok,
            error: err_msg.clone(),
            body: if ok {
                Some(serde_json::json!({"ok": true}))
            } else {
                None
            },
        };
        let resp_line = serde_json::to_string(&resp)
            .map_err(|e| TestCaseError::fail(format!("response serialize failed: {e}")))?;
        prop_assert!(!resp_line.contains('\n'));
        if err_msg.is_none() {
            prop_assert!(!resp_line.contains("\"error\":"));
        }
        let decoded_resp: ControlResponse = serde_json::from_str(&resp_line)
            .map_err(|e| TestCaseError::fail(format!("response deserialize failed: {e}")))?;
        prop_assert_eq!(decoded_resp, resp);
    }

    #[test]
    fn prop_node_control_refuses_migrations_and_unknown_inspect_cleanly(
        world in arb_slug(),
        actor in arb_slug(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let result: Result<(), TestCaseError> = rt.block_on(async move {
            let dir = tempfile::tempdir()
                .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
            let host = Arc::new(
                HostLifecycle::open(dir.path())
                    .map_err(|e| TestCaseError::fail(format!("HostLifecycle::open failed: {e:#}")))?,
            );
            let core = WorldCore::new("main", WorldLimits::default())
                .map_err(|e| TestCaseError::fail(format!("WorldCore::new failed: {e:#}")))?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle, None));
            let ctrl = NodeControl::new(hub, host, None);

            prop_assert_eq!(ctrl.root(), dir.path());

            let list_resp = ctrl.handle(ControlRequest::List).await;
            prop_assert!(list_resp.ok);
            prop_assert!(list_resp.body.is_some());

            let mig_out = ctrl
                .handle(ControlRequest::MigrateOut {
                    world: world.clone(),
                    path: dir.path().join("out.exp"),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!mig_out.ok);
            prop_assert!(mig_out.error.is_some());

            let abort_mig = ctrl
                .handle(ControlRequest::AbortMigration {
                    world: world.clone(),
                    actor,
                })
                .await;
            prop_assert!(!abort_mig.ok);
            prop_assert!(abort_mig.error.is_some());

            let missing_world = format!("missing-{world}");
            let inspect_resp = ctrl
                .handle(ControlRequest::Inspect {
                    world: missing_world,
                })
                .await;
            prop_assert!(!inspect_resp.ok);
            prop_assert!(inspect_resp.error.is_some());
            Ok(())
        });
        result?;
    }
}
