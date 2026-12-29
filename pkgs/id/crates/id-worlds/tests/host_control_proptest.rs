//! Property-based tests for `id_worlds::host_control`.

#![cfg(unix)]

use std::path::{Path, PathBuf};

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

proptest! {
    #[test]
    fn socket_path_appends_control_socket_name(
        segments in prop::collection::vec("[a-z0-9_-]{1,12}", 1..=5),
    ) {
        let mut root = PathBuf::from("/tmp");
        for seg in segments {
            root.push(seg);
        }
        let sock = socket_path(&root);
        prop_assert_eq!(sock.parent(), Some(root.as_path()));
        prop_assert_eq!(
            sock.file_name().and_then(|name| name.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
    }

    #[test]
    fn parse_source_roundtrips_32_byte_hex_case_insensitively(
        key in any::<[u8; 32]>(),
        upper_mask in prop::collection::vec(any::<bool>(), 64),
    ) {
        let lower = encode_hex(&key);
        let parsed_lower = parse_source(&lower)
            .map_err(|err| TestCaseError::fail(format!("lowercase parse failed: {err}")))?;
        prop_assert_eq!(parsed_lower, key);

        let mixed: String = lower
            .chars()
            .enumerate()
            .map(|(idx, ch)| {
                if upper_mask.get(idx).copied().unwrap_or(false) {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect();
        let parsed_mixed = parse_source(&mixed)
            .map_err(|err| TestCaseError::fail(format!("mixed-case parse failed: {err}")))?;
        prop_assert_eq!(parsed_mixed, key);
    }

    #[test]
    fn parse_source_rejects_wrong_byte_lengths(
        bytes in prop::collection::vec(any::<u8>(), 0..=64)
            .prop_filter("length != 32", |b| b.len() != 32),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert!(parse_source(&encoded).is_err());
    }

    #[test]
    fn parse_source_rejects_non_hex_ascii_in_64_char_input(
        key in any::<[u8; 32]>(),
        pos in 0usize..64,
        bad_byte in (0u8..=127u8).prop_filter("non-hex ASCII", |b| !b.is_ascii_hexdigit()),
    ) {
        let mut chars: Vec<char> = encode_hex(&key).chars().collect();
        chars[pos] = char::from(bad_byte);
        let corrupted: String = chars.into_iter().collect();
        prop_assert!(parse_source(&corrupted).is_err());
    }

    #[test]
    fn control_request_roundtrips_and_rejects_unknown_fields(
        world in "[a-z0-9_-]{1,16}",
        actor in "[a-z0-9_-]{1,16}",
        pinned in any::<bool>(),
        disk_bytes in prop::option::of(1u64..=1_000_000_000),
        writer_entries in prop::option::of(0u64..=100_000),
        writer_sequence in prop::option::of(0u64..=100_000),
    ) {
        let samples = vec![
            (ControlRequest::List, "list"),
            (ControlRequest::Inspect { world: world.clone() }, "inspect"),
            (ControlRequest::Start { world: world.clone(), actor: actor.clone() }, "start"),
            (ControlRequest::Stop { world: world.clone(), actor: actor.clone() }, "stop"),
            (ControlRequest::Archive { world: world.clone(), actor: actor.clone() }, "archive"),
            (ControlRequest::Restore { world: world.clone(), actor: actor.clone() }, "restore"),
            (ControlRequest::Adopt { world: world.clone(), actor: actor.clone() }, "adopt"),
            (ControlRequest::SetPinned { world: world.clone(), pinned }, "set_pinned"),
            (ControlRequest::SetDiskLimit { world: world.clone(), bytes: disk_bytes }, "set_disk_limit"),
            (
                ControlRequest::ReplicaStatus {
                    name: world.clone(),
                    writer_entries,
                    writer_sequence,
                },
                "replica_status",
            ),
            (ControlRequest::ReplicaList, "replica_list"),
            (ControlRequest::ReplicaRemove { name: world.clone() }, "replica_remove"),
            (
                ControlRequest::AbortMigration {
                    world: world.clone(),
                    actor: actor.clone(),
                },
                "abort_migration",
            ),
        ];

        for (req, expected_op) in samples {
            let mut val = serde_json::to_value(&req)
                .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
            prop_assert_eq!(
                val.get("op").and_then(serde_json::Value::as_str),
                Some(expected_op)
            );
            let decoded: ControlRequest = serde_json::from_value(val.clone())
                .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
            // Computed before `req` is moved into the equality assert below.
            let is_unit_variant = matches!(req, ControlRequest::List | ControlRequest::ReplicaList);
            prop_assert_eq!(decoded, req);

            // Injecting an unknown field must fail due to #[serde(deny_unknown_fields)]
            // for struct variants. Unit variants (List, ReplicaList) are exempt:
            // serde's internally-tagged representation cannot deny unknown
            // fields on a unit variant, so there is nothing to assert there
            // (verified per-variant against the current production enum).
            if !is_unit_variant {
                if let Some(map) = val.as_object_mut() {
                    map.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
                    let rejected: Result<ControlRequest, _> = serde_json::from_value(val);
                    prop_assert!(rejected.is_err());
                }
            }
        }
    }

    #[test]
    fn control_response_roundtrips_and_omits_none_fields(
        ok in any::<bool>(),
        error in prop::option::of("[a-zA-Z0-9 _:-]{1,32}"),
        count in prop::option::of(0u64..=10_000),
    ) {
        let response = ControlResponse {
            ok,
            error: error.clone(),
            body: count.map(|n| serde_json::json!({ "count": n })),
        };
        let mut val = serde_json::to_value(&response)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;
        prop_assert_eq!(obj.contains_key("error"), error.is_some());
        prop_assert_eq!(obj.contains_key("body"), count.is_some());

        let decoded: ControlResponse = serde_json::from_value(val.clone())
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, response);

        if let Some(map) = val.as_object_mut() {
            map.insert("rogue".to_owned(), serde_json::json!(123));
            let rejected: Result<ControlResponse, _> = serde_json::from_value(val);
            prop_assert!(rejected.is_err());
        }
    }
}

#[test]
fn socket_path_on_relative_root_joins_host_sock() {
    assert_eq!(
        socket_path(Path::new("data-root")),
        PathBuf::from("data-root/host.sock")
    );
}
