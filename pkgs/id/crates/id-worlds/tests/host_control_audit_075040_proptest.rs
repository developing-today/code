//! Property-based and boundary integration tests for `host_control`
//! (`#10696`, `#10697`, `#20627`, `#20628`).
//!
//! Run `075040` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, bind, parse_source, socket_path, try_request,
};
use proptest::prelude::*;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Minimal RAII temp directory so this test requires no `tempfile` dependency.
struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-hc-075040-{pid}-{id}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn req_strategy() -> impl Strategy<Value = ControlRequest> {
    let ident = "[a-z][a-z0-9_-]{0,16}";
    prop_oneof![
        Just(ControlRequest::List),
        Just(ControlRequest::ReplicaList),
        ident.prop_map(|world| ControlRequest::Inspect { world }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::Start { world, actor }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::Stop { world, actor }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::Archive { world, actor }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::Restore { world, actor }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::Adopt { world, actor }),
        (ident, any::<bool>())
            .prop_map(|(world, pinned)| ControlRequest::SetPinned { world, pinned }),
        (ident, prop::option::of(any::<u64>()))
            .prop_map(|(world, bytes)| ControlRequest::SetDiskLimit { world, bytes }),
        (ident, ident).prop_map(|(world, jurisdiction)| ControlRequest::BindJurisdiction {
            world,
            jurisdiction,
        }),
        (ident, ident, ident).prop_map(|(world, region, shard)| ControlRequest::BindRegion {
            world,
            region,
            shard,
        }),
        ident.prop_map(|name| ControlRequest::ReplicaRemove { name }),
        (ident, ident).prop_map(|(world, actor)| ControlRequest::AbortMigration { world, actor }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Every `ControlRequest` variant round-trips identically through JSON.
    #[test]
    fn prop_control_request_json_roundtrip_all_variants(req in req_strategy()) {
        let encoded = serde_json::to_string(&req).unwrap();
        let decoded: ControlRequest = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, req);
    }

    /// Manual `ControlRequest::deserialize` closes serde's unit-variant
    /// `deny_unknown_fields` loophole for both `list` and `replica_list`.
    #[test]
    fn prop_unit_variants_reject_unknown_fields(
        is_replica in any::<bool>(),
        extra_key in "[a-z_]{1,16}".prop_filter("must not be op", |k| k != "op"),
        extra_val in "[a-z0-9]{0,16}",
    ) {
        let op = if is_replica { "replica_list" } else { "list" };
        let raw = serde_json::json!({ "op": op, extra_key: extra_val }).to_string();
        let err = serde_json::from_str::<ControlRequest>(&raw).unwrap_err();
        let msg = err.to_string();
        prop_assert!(
            msg.contains("unknown field in control request"),
            "unexpected error for {op}: {msg}"
        );
    }

    /// `parse_source` accepts strictly 64 ASCII hex characters and rejects
    /// shorter, longer, or non-hex inputs.
    #[test]
    fn prop_parse_source_accepts_only_valid_64_hex(raw in "[\\x20-\\x7e]{0,80}") {
        let is_valid = raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit());
        prop_assert_eq!(parse_source(&raw).is_ok(), is_valid);
    }
}

#[tokio::test]
async fn boundary_socket_path_and_try_request_missing_socket() {
    let root = TempRoot::new();
    assert_eq!(
        socket_path(root.path()),
        root.path().join(CONTROL_SOCKET_NAME)
    );
    let res = try_request(root.path(), &ControlRequest::List)
        .await
        .unwrap();
    assert_eq!(res, None);
}

#[tokio::test]
async fn boundary_bind_sets_owner_only_mode_and_refuses_second_host() {
    let root = TempRoot::new();
    let listener = bind(root.path()).unwrap();
    let path = socket_path(root.path());
    let mode = std::fs::symlink_metadata(&path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "control socket must be owner-only (0600)");

    let second = bind(root.path());
    assert!(
        second.is_err(),
        "second bind on live socket must fail closed"
    );
    drop(listener);
}
