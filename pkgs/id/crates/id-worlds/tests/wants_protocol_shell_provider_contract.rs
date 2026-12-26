//! Contract tests pinning the F13.7 client-provider shell wire frames
//! (`provider_offer`, `provider_request`, `provider_reply`) and `result_event`
//! error/reason envelopes referenced by `WANTS_PROTOCOL.md` Section 3 & 4.3.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 3. Response Events and Error Codes`)
//! vs `pkgs/id/crates/id-worlds/src/shell_contract.rs`,
//! `pkgs/id/crates/id-worlds/src/world/provider_broker.rs`, and
//! `pkgs/id/contract/shell-contract.v1.json`.
//!
//! Refs #20792, #20785, #5532.

use id_worlds::shell_contract::{FrameClass, Phase, ShellContract};
use id_worlds::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, CapError, MAX_NAME_BYTES, result_event,
};
use serde_json::json;

#[test]
fn shell_contract_marks_client_provider_frames_ephemeral_and_joined_only() {
    let embedded = ShellContract::embedded();
    assert!(embedded.is_ok());
    if let Ok(contract) = embedded {
        let offer = contract.client_frames.get("provider_offer");
        assert!(offer.is_some());
        if let Some(spec) = offer {
            assert_eq!(spec.class, FrameClass::Ephemeral);
            assert_eq!(spec.phases, vec![Phase::Joined]);
        }

        let reply = contract.client_frames.get("provider_reply");
        assert!(reply.is_some());
        if let Some(spec) = reply {
            assert_eq!(spec.class, FrameClass::Ephemeral);
            assert_eq!(spec.phases, vec![Phase::Joined]);
        }

        let request = contract.server_frames.get("provider_request");
        assert!(request.is_some());
        if let Some(spec) = request {
            assert_eq!(spec.class, FrameClass::Ephemeral);
            assert!(spec.fields.contains_key("nonce"));
            assert!(spec.fields.contains_key("provider"));
            assert!(spec.fields.contains_key("args"));
            assert!(spec.fields.contains_key("deadline_ms"));
        }
    }
}

#[test]
fn shell_contract_accepts_client_catalog_provider_frames_and_rejects_wrong_phases() {
    let embedded = ShellContract::embedded();
    assert!(embedded.is_ok());
    if let Ok(contract) = embedded {
        let catalog_names: Vec<&str> = CLIENT_CATALOG_ENTRIES
            .iter()
            .map(|entry| entry.name)
            .collect();
        assert!(!catalog_names.is_empty());
        for name in &catalog_names {
            assert!(name.starts_with(CLIENT_PROVIDER_NAMESPACE));
            assert!(name.len() <= MAX_NAME_BYTES);
        }

        let offer_frame = json!({
            "type": "provider_offer",
            "providers": catalog_names,
        });
        assert_eq!(
            contract.check_client_frame(&offer_frame, Phase::Joined),
            Ok("provider_offer")
        );
        for forbidden_phase in [Phase::Opening, Phase::Query, Phase::Install, Phase::Closed] {
            assert!(
                contract
                    .check_client_frame(&offer_frame, forbidden_phase)
                    .is_err()
            );
        }

        for entry in CLIENT_CATALOG_ENTRIES {
            let req_frame = json!({
                "type": "provider_request",
                "nonce": "deadbeef01020304",
                "provider": entry.name,
                "args": {},
                "deadline_ms": 30_000_u64,
            });
            assert_eq!(
                contract.check_server_frame(&req_frame),
                Ok("provider_request")
            );
        }

        let ok_reply = json!({
            "type": "provider_reply",
            "nonce": "deadbeef01020304",
            "ok": true,
            "result_hex": "68656c6c6f",
        });
        assert_eq!(
            contract.check_client_frame(&ok_reply, Phase::Joined),
            Ok("provider_reply")
        );

        let err_reply = json!({
            "type": "provider_reply",
            "nonce": "deadbeef01020304",
            "ok": false,
            "error": "user_declined",
        });
        assert_eq!(
            contract.check_client_frame(&err_reply, Phase::Joined),
            Ok("provider_reply")
        );
        for forbidden_phase in [Phase::Opening, Phase::Query, Phase::Install, Phase::Closed] {
            assert!(
                contract
                    .check_client_frame(&err_reply, forbidden_phase)
                    .is_err()
            );
        }
    }
}

#[test]
fn shell_contract_rejects_malformed_provider_request_fields() {
    let embedded = ShellContract::embedded();
    assert!(embedded.is_ok());
    if let Ok(contract) = embedded {
        // Non-object `args` must be rejected (aligned with WANTS_PROTOCOL.md Section 1).
        let bad_args = json!({
            "type": "provider_request",
            "nonce": "deadbeef",
            "provider": "client.file.read",
            "args": ["not-an-object"],
            "deadline_ms": 30_000_u64,
        });
        assert!(contract.check_server_frame(&bad_args).is_err());

        // Non-hex / odd-length `nonce` must be rejected.
        let bad_nonce = json!({
            "type": "provider_request",
            "nonce": "abc",
            "provider": "client.file.read",
            "args": {},
            "deadline_ms": 30_000_u64,
        });
        assert!(contract.check_server_frame(&bad_nonce).is_err());

        // Missing `deadline_ms` must be rejected.
        let missing_deadline = json!({
            "type": "provider_request",
            "nonce": "deadbeef",
            "provider": "client.file.read",
            "args": {},
        });
        assert!(contract.check_server_frame(&missing_deadline).is_err());

        // Provider name exceeding contract's 128-byte cap must be rejected.
        let oversized_provider = format!("client.{}", "a".repeat(122));
        let too_long = json!({
            "type": "provider_request",
            "nonce": "deadbeef",
            "provider": oversized_provider,
            "args": {},
            "deadline_ms": 30_000_u64,
        });
        assert!(contract.check_server_frame(&too_long).is_err());
    }
}

#[test]
fn result_event_encodes_provider_broker_and_restart_error_envelopes() {
    let cases = [
        (
            "r-restart",
            CapError::actor_denied_with("restarted"),
            "actor_denied",
            Some("restarted"),
        ),
        (
            "r-unattr",
            CapError::actor_denied_with("unattributed"),
            "actor_denied",
            Some("unattributed"),
        ),
        (
            "r-timeout",
            CapError::failed_with("provider_timeout"),
            "failed",
            Some("provider_timeout"),
        ),
        (
            "r-disc",
            CapError::failed_with("provider_disconnected"),
            "failed",
            Some("provider_disconnected"),
        ),
        (
            "r-unavail",
            CapError::failed_with("provider_unavailable"),
            "failed",
            Some("provider_unavailable"),
        ),
        (
            "r-busy",
            CapError::failed_with("provider_busy"),
            "failed",
            Some("provider_busy"),
        ),
        (
            "r-malformed",
            CapError::failed_with("malformed_reply"),
            "failed",
            Some("malformed_reply"),
        ),
        (
            "r-args",
            CapError::bad_args_with("args_too_large"),
            "bad_args",
            Some("args_too_large"),
        ),
        (
            "r-big",
            CapError::result_too_large(),
            "result_too_large",
            None,
        ),
    ];

    for (req_id, err, expected_code, expected_reason) in cases {
        let raw = result_event(req_id, Err(err));
        let parsed = serde_json::from_str::<serde_json::Value>(&raw);
        assert!(parsed.is_ok());
        if let Ok(value) = parsed {
            assert_eq!(value["cap"], json!("result"));
            assert_eq!(value["id"], json!(req_id));
            assert_eq!(value["ok"], json!(false));
            assert_eq!(value["error"], json!(expected_code));
            match expected_reason {
                Some(reason) => assert_eq!(value["reason"], json!(reason)),
                None => assert!(value.get("reason").is_none()),
            }
        }
    }
}
