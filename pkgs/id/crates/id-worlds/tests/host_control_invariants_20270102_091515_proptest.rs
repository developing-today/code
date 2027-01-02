//! Property-based integration invariants for `id_worlds::host_control`.
//!
//! Verifies `ControlRequest` and `ControlResponse` JSON round-trips, custom
//! `deny_unknown_fields` enforcement on unit variants (`list`, `replica_list`)
//! and struct variants, `parse_source` 32-byte hex decoding and rejection of
//! malformed keys, and `socket_path` path construction.

use std::path::PathBuf;

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}"
}

fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

proptest! {
    #[test]
    fn prop_control_request_json_roundtrip_across_variants(
        world in arb_ident(),
        actor in arb_ident(),
        jurisdiction in arb_ident(),
        region in arb_ident(),
        shard in arb_ident(),
        pinned in any::<bool>(),
        disk_limit in proptest::option::of(any::<u64>()),
        writer_entries in proptest::option::of(any::<u64>()),
        writer_sequence in proptest::option::of(any::<u64>()),
        head_entries in any::<u64>(),
        restart_live in any::<bool>(),
    ) {
        let requests = vec![
            ControlRequest::List,
            ControlRequest::Inspect { world: world.clone() },
            ControlRequest::Start {
                world: world.clone(),
                actor: actor.clone(),
            },
            ControlRequest::Stop {
                world: world.clone(),
                actor: actor.clone(),
            },
            ControlRequest::Archive {
                world: world.clone(),
                actor: actor.clone(),
            },
            ControlRequest::Restore {
                world: world.clone(),
                actor: actor.clone(),
            },
            ControlRequest::Adopt {
                world: world.clone(),
                actor: actor.clone(),
            },
            ControlRequest::SetPinned {
                world: world.clone(),
                pinned,
            },
            ControlRequest::SetDiskLimit {
                world: world.clone(),
                bytes: disk_limit,
            },
            ControlRequest::BindJurisdiction {
                world: world.clone(),
                jurisdiction,
            },
            ControlRequest::BindRegion {
                world: world.clone(),
                region,
                shard,
            },
            ControlRequest::ReplicaList,
            ControlRequest::ReplicaStatus {
                name: world.clone(),
                writer_entries,
                writer_sequence,
            },
            ControlRequest::ReplicaRemove {
                name: world.clone(),
            },
            ControlRequest::MigrateCommit {
                world: world.clone(),
                journal_digest: format!("blake3:{}", "a".repeat(64)),
                head_entries,
                actor: actor.clone(),
            },
            ControlRequest::MigrateRollback {
                world: world.clone(),
                journal_digest: format!("blake3:{}", "b".repeat(64)),
                restart_live,
                actor: actor.clone(),
            },
            ControlRequest::AbortMigration { world, actor },
        ];

        for req in requests {
            let Ok(encoded) = serde_json::to_string(&req) else {
                return Err(TestCaseError::fail("ControlRequest serialize failed"));
            };
            let Ok(decoded) = serde_json::from_str::<ControlRequest>(&encoded) else {
                return Err(TestCaseError::fail("ControlRequest deserialize failed"));
            };
            prop_assert_eq!(decoded, req);
        }
    }

    #[test]
    fn prop_control_request_rejects_unknown_fields_on_unit_and_struct_variants(
        extra_key in "[a-z]{4,12}",
        world in arb_ident(),
    ) {
        prop_assume!(extra_key != "op" && extra_key != "world");

        let list_with_extra = serde_json::json!({
            "op": "list",
            extra_key.clone(): true,
        });
        prop_assert!(serde_json::from_value::<ControlRequest>(list_with_extra).is_err());

        let replica_list_with_extra = serde_json::json!({
            "op": "replica_list",
            extra_key.clone(): 42,
        });
        prop_assert!(serde_json::from_value::<ControlRequest>(replica_list_with_extra).is_err());

        let inspect_with_extra = serde_json::json!({
            "op": "inspect",
            "world": world,
            extra_key: "unexpected",
        });
        prop_assert!(serde_json::from_value::<ControlRequest>(inspect_with_extra).is_err());
    }

    #[test]
    fn prop_control_response_roundtrip_and_unknown_field_rejection(
        ok in any::<bool>(),
        err_msg in proptest::option::of("[a-zA-Z0-9 _:-]{1,40}"),
        body_num in proptest::option::of(any::<i64>()),
        extra_key in "[a-z]{5,12}",
    ) {
        prop_assume!(extra_key != "ok" && extra_key != "error" && extra_key != "body");

        let resp = ControlResponse {
            ok,
            error: err_msg,
            body: body_num.map(serde_json::Value::from),
        };
        let Ok(encoded) = serde_json::to_string(&resp) else {
            return Err(TestCaseError::fail("ControlResponse serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ControlResponse>(&encoded) else {
            return Err(TestCaseError::fail("ControlResponse deserialize failed"));
        };
        prop_assert_eq!(decoded, resp);

        let with_extra = serde_json::json!({
            "ok": ok,
            extra_key: 1,
        });
        prop_assert!(serde_json::from_value::<ControlResponse>(with_extra).is_err());
    }

    #[test]
    fn prop_parse_source_roundtrips_32_byte_hex_and_rejects_malformed(
        key in any::<[u8; 32]>(),
        short_hex in "[0-9a-f]{0,63}",
        bad_char in "[g-zG-Z]",
    ) {
        let lower = hex_lower(&key);
        let upper = hex_upper(&key);
        let Ok(parsed_lower) = parse_source(&lower) else {
            return Err(TestCaseError::fail("parse_source failed on valid lowercase hex"));
        };
        let Ok(parsed_upper) = parse_source(&upper) else {
            return Err(TestCaseError::fail("parse_source failed on valid uppercase hex"));
        };
        prop_assert_eq!(parsed_lower, key);
        prop_assert_eq!(parsed_upper, key);

        prop_assert!(parse_source(&short_hex).is_err());

        let too_long = format!("{lower}00");
        prop_assert!(parse_source(&too_long).is_err());

        let non_hex = format!("{}{bad_char}", &lower[..63]);
        prop_assert!(parse_source(&non_hex).is_err());
    }

    #[test]
    fn prop_socket_path_appends_control_socket_name(
        seg_a in arb_ident(),
        seg_b in arb_ident(),
    ) {
        let root = PathBuf::from("/var/lib").join(&seg_a).join(&seg_b);
        let sock = socket_path(&root);
        prop_assert_eq!(sock.parent(), Some(root.as_path()));
        prop_assert_eq!(
            sock.file_name().and_then(|n| n.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
    }
}
