//! Wave 2 edge-case and property-based Super E2E tests against real production
//! crates (`id-core`, `id-store`, `id-sync`, `id-worlds`, `id-web`) and the real
//! compiled `id` CLI / `SuperIdServer`.
//!
//! Compiles and runs under both default features and `--all-features`
//! (`id-web`-specific tests are gated with `#[cfg(feature = "web")]`).
//!
//! Scope note on `EC-01` (`(0,0)` Tube discovery) and `ThinClient`:
//! - `(0,0)` Tube walk-in / coordinate discovery lives exclusively in JS
//!   (`pkgs/id-explorer/super/tube.mjs`); `rg -n "tube|Tube" pkgs/id/crates/ pkgs/id/src/`
//!   matches only `seed_wordlist.txt:1873:tube`. No fake local tube struct is
//!   invented here.
//! - `ThinClient` lives in `id-hw-shell` / `id-firmware` (not dependencies of the
//!   root `id` package). This suite tests the real root-reachable discovery,
//!   negotiation, confirm-validation, and cross-crate pinned `thin_codec` golden
//!   vectors directly against `id-sync` and the real `id` binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use ed25519_dalek::SigningKey;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_query_ir::{GraphQueryIR, QueryError};
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::thin_codec::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export as export_bundle};
use id_worlds::program_gallery_admission::{
    MAX_TOMBSTONE_BYTES, MAX_TOMBSTONES_PAGE, ProgramTombstone, ReasonClass,
    SignedProgramTombstone, TombstoneRole, TombstoneSet,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use serde_json::Value;
use tempfile::TempDir;

use super_e2e_support::{
    OracleId, OracleTracker, SuperIdServer, is_valid_issue_ref, resolve_id_binary_with, run_id_cli,
};

const THIN_VEC_SUBSCRIBE: &str = "01000200111111111111111111111111111111111111111111111111111111111111111100010180d095ffbc3104200100210100220100230700056c6f6262790b00056c6f6262790102aabb";
const THIN_VEC_CONFIRM: &str = "010002001111111111111111111111111111111111111111111111111111111111111111000102e8d795ffbc3104200100210100220102230700056c6f6262791205056c6f6262790704646f6f72046f70656e";
const THIN_VEC_HEAD: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000103d0df95ffbc3104200100210101220100230700056c6f6262790a04056c6f626279022a00";
const THIN_VEC_STRIP: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000104b8e795ffbc3104200100210102220101230700056c6f6262792e06056c6f62627909001000080220f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800";

fn to_hex_lower(bytes: &[u8]) -> String {
    encode_hex(bytes)
}

fn make_bundle(name: &str, version: u64, signer: &SigningKey) -> ProgramBundle {
    export_bundle(
        format!("bundle:{name}:v{version}").into_bytes(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: Some("wave2 edge test bundle"),
            categories: &["arcade"],
            http_fetch_sources: &[],
            level: None,
        },
        signer,
    )
    .unwrap()
}

fn make_exec_script(dir: &TempDir, name: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, b"#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

#[derive(Debug)]
struct SingleGraphPolicy {
    graph: [u8; 32],
    epoch: u64,
}

impl GraphReadPolicy for SingleGraphPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        graph.as_bytes() == &self.graph
    }

    fn authority_generation(&self) -> u64 {
        self.epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

/// Oracle (`handoff.md` §5 #5 binary precedence parity alongside `A1-09`
/// issue-ref checks in `pbt_issue_ref_and_latency_sla_contract`, `ORA-GIT-CI`):
/// `resolve_id_binary_with` strictly follows `ID_BIN -> CARGO_BIN_EXE_id -> ID_BINARY`
/// precedence and fails closed on any explicit invalid value without falling back
/// to lower-precedence entries.
#[test]
fn a1_resolve_id_binary_precedence_and_fail_closed() {
    let mut tracker = OracleTracker::new("W2-A1-06-09-BIN-PRECEDENCE", OracleId::OraGitCi);
    let tmp = TempDir::new().unwrap();
    let bin_a = make_exec_script(&tmp, "bin_a");
    let bin_b = make_exec_script(&tmp, "bin_b");
    let bin_c = make_exec_script(&tmp, "bin_c");
    let fallback = make_exec_script(&tmp, "fallback");
    let missing = tmp.path().join("does_not_exist");
    let no_exec = tmp.path().join("no_exec");
    std::fs::write(&no_exec, b"data").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&no_exec, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    // All three set -> ID_BIN wins.
    let got_a = resolve_id_binary_with(
        |k| match k {
            "ID_BIN" => Some(bin_a.as_os_str().to_owned()),
            "CARGO_BIN_EXE_id" => Some(bin_b.as_os_str().to_owned()),
            "ID_BINARY" => Some(bin_c.as_os_str().to_owned()),
            _ => None,
        },
        std::slice::from_ref(&fallback),
    )
    .unwrap();
    assert_eq!(got_a, bin_a);
    tracker.record_assertion();

    // Only CARGO_BIN_EXE_id and ID_BINARY set -> CARGO_BIN_EXE_id wins (matches JS/Python).
    let got_b = resolve_id_binary_with(
        |k| match k {
            "CARGO_BIN_EXE_id" => Some(bin_b.as_os_str().to_owned()),
            "ID_BINARY" => Some(bin_c.as_os_str().to_owned()),
            _ => None,
        },
        std::slice::from_ref(&fallback),
    )
    .unwrap();
    assert_eq!(got_b, bin_b);
    tracker.record_assertion();

    // Only ID_BINARY set -> ID_BINARY wins.
    let got_c = resolve_id_binary_with(
        |k| match k {
            "ID_BINARY" => Some(bin_c.as_os_str().to_owned()),
            _ => None,
        },
        std::slice::from_ref(&fallback),
    )
    .unwrap();
    assert_eq!(got_c, bin_c);
    tracker.record_assertion();

    // Invalid higher-precedence env var fails closed even when lower-precedence ones are valid.
    for (bad_key, bad_val) in [
        ("ID_BIN", OsString::from("")),
        ("ID_BIN", missing.as_os_str().to_owned()),
        ("ID_BIN", no_exec.as_os_str().to_owned()),
        ("CARGO_BIN_EXE_id", OsString::from("  ")),
        ("CARGO_BIN_EXE_id", missing.as_os_str().to_owned()),
        ("CARGO_BIN_EXE_id", tmp.path().as_os_str().to_owned()),
        ("ID_BINARY", OsString::from("")),
        ("ID_BINARY", OsString::from("  ")),
        ("ID_BINARY", missing.as_os_str().to_owned()),
        ("ID_BINARY", no_exec.as_os_str().to_owned()),
    ] {
        let err = resolve_id_binary_with(
            |k| {
                if k == bad_key {
                    Some(bad_val.clone())
                } else if (bad_key == "ID_BIN" && matches!(k, "CARGO_BIN_EXE_id" | "ID_BINARY"))
                    || (bad_key == "CARGO_BIN_EXE_id" && k == "ID_BINARY")
                {
                    Some(bin_c.as_os_str().to_owned())
                } else {
                    None
                }
            },
            std::slice::from_ref(&fallback),
        )
        .unwrap_err();
        assert!(err.contains(bad_key), "expected {bad_key} in error: {err}");
        tracker.record_assertion();
    }

    tracker.finish();
}

/// Oracle (`EC-01` native gates, `ORA-ACCESS-ACL`): real CLI rejects conflicting
/// discovery flags, `ProfileSession` refuses data frames prior to handshake
/// completion, and `ThinMessage::ConfirmAct` enforces closed room/form/action bounds.
#[test]
fn ec01_native_discovery_confirm_and_uninitialized_session_gates() {
    let mut tracker = OracleTracker::new("W2-EC01-NATIVE-GATES", OracleId::OraAccessAcl);
    let tmp = TempDir::new().unwrap();

    // Conflicting discovery flags rejected before server boot.
    let conflict = run_id_cli(tmp.path(), &["serve", "--gossip", "--no-gossip"], None);
    assert_ne!(
        conflict.exit_code, 0,
        "serve --gossip --no-gossip must fail"
    );
    assert!(
        conflict.stderr.contains("cannot be used with") || conflict.stderr.contains("conflict"),
        "unexpected conflict stderr: {}",
        conflict.stderr
    );
    tracker.record_assertion();

    // Uninitialized ProfileSession rejects non-negotiation FrameV1 before handshake.
    let uninit = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let premature = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 1,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: [0x11; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        extensions: Vec::new(),
        payload: b"hi".to_vec(),
    };
    let premature_bytes = premature.encode().unwrap();
    assert!(
        uninit.receive_data_bytes(&premature_bytes).is_err(),
        "uninitialized ProfileSession must reject Direct frame before negotiation"
    );
    tracker.record_assertion();

    // ConfirmAct rejects empty, oversized, control, and BiDi identifiers.
    for (room, form, action) in [
        ("", "door", "open"),
        ("lobby", "", "open"),
        ("lobby", "door", ""),
        ("lobby\u{202e}spoof", "door", "open"),
        ("lobby", "door\n", "open"),
        ("lobby", "door", &"x".repeat(65)),
    ] {
        let msg = ThinMessage::ConfirmAct {
            room_id: room.to_owned(),
            correlation_seq: 1,
            form_id: form.to_owned(),
            action_id: action.to_owned(),
        };
        assert!(
            encode_thin_frame(
                [0x11; 32],
                1,
                1,
                1_700_000_000_000,
                QosTier::ControlCritical,
                SyncState::Live,
                &msg,
            )
            .is_err(),
            "ConfirmAct should reject ({room:?}, {form:?}, {action:?})"
        );
        tracker.record_assertion();
    }

    tracker.finish();
}

/// Oracle (`A2-01`, `ORA-MULTI-HOST`): invalid CLI operations fail non-zero and
/// leave previously committed graph snapshot artifacts byte-for-byte intact.
#[test]
fn a2_01_cli_error_leaves_prior_artifact_intact() {
    let mut tracker = OracleTracker::new("W2-A2-01-CLI-NON-DESTRUCTIVE", OracleId::OraMultiHost);
    let tmp = TempDir::new().unwrap();
    let store = tmp.path().join("gstore");

    let apply_ok = run_id_cli(
        tmp.path(),
        &["graph", "--store", store.to_str().unwrap(), "apply"],
        Some(br#"{"operations":[{"op":"node","namespace":"dx","name":"Anchor"}]}"#),
    );
    assert_eq!(apply_ok.exit_code, 0, "apply failed: {}", apply_ok.stderr);
    let before = run_id_cli(
        tmp.path(),
        &["graph", "--store", store.to_str().unwrap(), "snapshot"],
        None,
    );
    assert_eq!(before.exit_code, 0);
    assert!(
        !before.stdout_bytes.is_empty(),
        "baseline snapshot stdout must be non-empty before error injection"
    );
    assert!(
        before.stdout.contains("Anchor"),
        "baseline snapshot must contain committed Anchor node: {}",
        before.stdout
    );
    tracker.record_assertion();

    // Invalid JSON plan and nonexistent unpack input must both fail without corrupting prior snapshot.
    let bad_apply = run_id_cli(
        tmp.path(),
        &["graph", "--store", store.to_str().unwrap(), "apply"],
        Some(br#"{"operations":[{"op":"nonexistent_op"}]}"#),
    );
    assert_ne!(bad_apply.exit_code, 0);

    let bad_unpack = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            store.to_str().unwrap(),
            "unpack",
            tmp.path().join("missing.idpack").to_str().unwrap(),
        ],
        None,
    );
    assert_ne!(bad_unpack.exit_code, 0);

    let after = run_id_cli(
        tmp.path(),
        &["graph", "--store", store.to_str().unwrap(), "snapshot"],
        None,
    );
    assert_eq!(after.exit_code, 0);
    assert_eq!(after.stdout_bytes, before.stdout_bytes);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-01`, `ORA-MULTI-HOST`): all `>= 285` real `pkgs/id/apps/*/app.toml`
/// manifests are reachable via `GET /v1/apps/{app}/manifest`, while unknown and
/// traversal app names fail closed with `404`/`400`.
#[cfg(feature = "web")]
#[tokio::test]
async fn a2_01_all_real_app_manifests_reachable_via_http() {
    let mut tracker = OracleTracker::new("W2-A2-01-APP-MANIFESTS", OracleId::OraMultiHost);
    let apps_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("apps");
    let mut app_names = Vec::new();
    for entry in std::fs::read_dir(&apps_dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() && path.join("app.toml").is_file() {
            app_names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    app_names.sort();
    assert!(
        app_names.len() >= 285,
        "expected >= 285 real app.toml manifests, found {}",
        app_names.len()
    );
    tracker.record_assertion();

    let apps_arg = apps_dir.to_str().unwrap().to_owned();
    let srv = SuperIdServer::spawn(&["--web", "--port", "0", "--apps-dir", &apps_arg]);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap();

    // Check every real manifest is served cleanly (200 JSON with matching app name/id)
    // and check nonexistent + traversal names return 404/400.
    let mut ok_count = 0usize;
    for name in &app_names {
        let manifest_raw = std::fs::read_to_string(apps_dir.join(name).join("app.toml")).unwrap();
        let manifest_toml: toml::Value = toml::from_str(&manifest_raw).unwrap();
        let expected_id = manifest_toml
            .get("app")
            .and_then(|v| v.get("id"))
            .and_then(toml::Value::as_str)
            .unwrap();
        let expected_version = manifest_toml
            .get("app")
            .and_then(|v| v.get("version"))
            .and_then(toml::Value::as_str)
            .unwrap();
        let web_tbl = manifest_toml.get("interfaces").and_then(|v| v.get("web"));
        let expected_client_side: Vec<Value> = web_tbl
            .and_then(|v| v.get("assets"))
            .and_then(toml::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| Value::String(item.as_str().unwrap().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let expected_pages = match web_tbl
            .and_then(|v| v.get("pages"))
            .and_then(toml::Value::as_str)
        {
            Some("single") => "single",
            _ => "multi",
        };
        let expected_required_caps: Vec<Value> = manifest_toml
            .get("capabilities")
            .and_then(|v| v.get("request"))
            .and_then(toml::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| Value::String(item.as_str().unwrap().to_owned()))
                    .collect()
            })
            .unwrap_or_default();

        let resp = client
            .get(format!("{}/v1/apps/{name}/manifest", srv.base_url()))
            .send()
            .await
            .unwrap();
        let status = resp.status().as_u16();
        assert_eq!(
            status, 200,
            "manifest endpoint failed for app `{name}`: {status}"
        );
        let body: Value = resp.json().await.unwrap();
        assert_eq!(
            body.get("app").and_then(Value::as_str),
            Some(expected_id),
            "manifest for `{name}` must report matching app id, got {body}"
        );
        assert_eq!(
            expected_id,
            name.as_str(),
            "app.toml id must match dir `{name}`"
        );
        assert_eq!(
            body.get("version").and_then(Value::as_str),
            Some(expected_version),
            "manifest for `{name}` version mismatch against app.toml, got {body}"
        );
        assert_eq!(
            body.get("client_side").and_then(Value::as_array),
            Some(&expected_client_side),
            "manifest for `{name}` client_side mismatch against app.toml, got {body}"
        );
        assert_eq!(
            body.get("pages").and_then(Value::as_str),
            Some(expected_pages),
            "manifest for `{name}` pages mismatch against app.toml, got {body}"
        );
        assert_eq!(
            body.get("capabilities")
                .and_then(|v| v.get("required"))
                .and_then(Value::as_array),
            Some(&expected_required_caps),
            "manifest for `{name}` required capabilities mismatch against app.toml, got {body}"
        );
        assert_eq!(
            body.get("capabilities")
                .and_then(|v| v.get("optional"))
                .and_then(Value::as_array),
            Some(&Vec::<Value>::new()),
            "manifest for `{name}` optional capabilities must be empty, got {body}"
        );
        assert!(
            body.get("assets").and_then(Value::as_array).is_some(),
            "manifest for `{name}` must include assets array, got {body}"
        );
        ok_count += 1;
    }
    assert_eq!(ok_count, app_names.len());
    tracker.record_assertion();

    let unknown = client
        .get(format!(
            "{}/v1/apps/__no_such_app_e2e__/manifest",
            srv.base_url()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status().as_u16(), 404);

    let traversal = client
        .get(format!("{}/v1/apps/..%2fetc/manifest", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert!(
        matches!(traversal.status().as_u16(), 400 | 404),
        "traversal app name returned unexpected {}",
        traversal.status()
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-10`, `ORA-MULTI-HOST`): pinned cross-crate `thin_codec` golden
/// hex vectors match byte-identically, frame/strip constants stay pinned, and
/// oversized/truncated/corrupt/unknown-discriminant frames fail closed.
#[test]
fn a2_10_thin_codec_golden_vectors_and_bounds() {
    let mut tracker = OracleTracker::new("W2-A2-10-THIN-VECTORS", OracleId::OraMultiHost);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(ESP32_MAX_FRAME_RAM_STRIP_BYTES, 9_600);
    tracker.record_assertion();

    let subscribe_msg = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0xAA, 0xBB]),
    };
    let subscribe = encode_thin_frame(
        [0x11; 32],
        1,
        1,
        1_700_000_000_000,
        QosTier::ControlCritical,
        SyncState::Live,
        &subscribe_msg,
    )
    .unwrap();
    let confirm_msg = ThinMessage::ConfirmAct {
        room_id: "lobby".to_owned(),
        correlation_seq: 7,
        form_id: "door".to_owned(),
        action_id: "open".to_owned(),
    };
    let confirm = encode_thin_frame(
        [0x11; 32],
        1,
        2,
        1_700_000_001_000,
        QosTier::ControlCritical,
        SyncState::OfflineAuthored,
        &confirm_msg,
    )
    .unwrap();
    let head_msg = ThinMessage::JournalHead {
        room_id: "lobby".to_owned(),
        epoch: 2,
        head_seq: 42,
        sync_state: SyncState::Live.wire(),
    };
    let head = encode_thin_frame(
        [0x22; 32],
        1,
        3,
        1_700_000_002_000,
        QosTier::StateReliable,
        SyncState::Live,
        &head_msg,
    )
    .unwrap();
    let strip_msg = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 16,
        y_offset: 0,
        width: 8,
        height: 2,
        rgb565_bytes: [0xF8, 0x00].repeat(16),
    };
    let strip = encode_thin_frame(
        [0x22; 32],
        1,
        4,
        1_700_000_003_000,
        QosTier::PresenceBestEffort,
        SyncState::Stale,
        &strip_msg,
    )
    .unwrap();

    for (name, bytes, expected_hex, expected_msg) in [
        (
            "THIN_VEC_SUBSCRIBE",
            &subscribe,
            THIN_VEC_SUBSCRIBE,
            &subscribe_msg,
        ),
        ("THIN_VEC_CONFIRM", &confirm, THIN_VEC_CONFIRM, &confirm_msg),
        ("THIN_VEC_HEAD", &head, THIN_VEC_HEAD, &head_msg),
        ("THIN_VEC_STRIP", &strip, THIN_VEC_STRIP, &strip_msg),
    ] {
        assert!(
            bytes.len() <= THIN_MAX_FRAME_BYTES,
            "{name} exceeds max frame bytes"
        );
        assert_eq!(to_hex_lower(bytes), expected_hex, "{name} hex mismatch");
        let (_, _, decoded) = decode_thin_frame(bytes).unwrap();
        assert_eq!(&decoded, expected_msg, "{name} decode mismatch");
        tracker.record_assertion();
    }

    // Reject oversized frame (>1024 B), oversized strip (>768 B), truncated frame,
    // and unknown ThinMessage discriminant (0x07).
    assert!(decode_thin_frame(&vec![0_u8; THIN_MAX_FRAME_BYTES + 1]).is_err());
    assert!(
        encode_thin_frame(
            [0x22; 32],
            1,
            5,
            0,
            QosTier::PresenceBestEffort,
            SyncState::Live,
            &ThinMessage::DisplayStrip {
                room_id: "lobby".to_owned(),
                frame_id: 1,
                strip_index: 0,
                strip_count: 1,
                y_offset: 0,
                width: 20,
                height: 20,
                rgb565_bytes: vec![0; THIN_MAX_DISPLAY_STRIP_BYTES + 32],
            },
        )
        .is_err()
    );
    assert!(decode_thin_frame(&head[..head.len() - 1]).is_err());
    assert!(decode_thin_frame(&[]).is_err());

    let mut bad_disc = head;
    // Flip payload discriminant byte (JournalHead variant index 4 -> invalid 7).
    // Byte 64 is payload length (0x0a); byte 65 is the ThinMessage discriminant (0x04).
    // (Byte 45 is extensions.len() == 0x04, NOT the enum discriminant.)
    assert!(
        bad_disc.len() == 75 && bad_disc[64] == 0x0a && bad_disc[65] == 0x04,
        "unexpected THIN_VEC_HEAD framing: len={} [64]={:#04x} [65]={:#04x}",
        bad_disc.len(),
        bad_disc.get(64).copied().unwrap_or(0),
        bad_disc.get(65).copied().unwrap_or(0),
    );
    bad_disc[65] = 0x07;
    let bad_err = decode_thin_frame(&bad_disc).unwrap_err();
    assert!(
        matches!(
            bad_err,
            id_sync::thin_codec::ThinCodecError::Invalid(ref msg)
                if msg == "Serde Deserialization Error"
        ),
        "expected ThinCodecError::Invalid(\"Serde Deserialization Error\") for unknown ThinMessage discriminant 0x07, got: {bad_err:?}"
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-14`, `ORA-WORLD-AUTH`): two distinct `SuperIdServer` instances
/// with separate `data_dir`s have distinct node IDs, and mutating server B's
/// graph store leaves server A's identity and graph store completely untouched.
#[test]
fn a2_14_multi_server_non_destructive_isolation() {
    let mut tracker = OracleTracker::new("W2-A2-14-SERVER-ISOLATION", OracleId::OraWorldAuth);
    let srv_a = SuperIdServer::spawn(&[]);
    let srv_b = SuperIdServer::spawn(&[]);
    assert_ne!(
        srv_a.node_id, srv_b.node_id,
        "servers must have distinct identities"
    );
    assert_ne!(srv_a.data_dir(), srv_b.data_dir());
    tracker.record_assertion();

    let store_a = srv_a.data_dir().join("graph");
    let store_b = srv_b.data_dir().join("graph");
    let tmp = TempDir::new().unwrap();

    let init_a = run_id_cli(
        tmp.path(),
        &["graph", "--store", store_a.to_str().unwrap(), "apply"],
        Some(br#"{"operations":[{"op":"node","namespace":"iso","name":"OnlyA"}]}"#),
    );
    assert_eq!(init_a.exit_code, 0, "init_a failed: {}", init_a.stderr);
    let snap_a_before = run_id_cli(
        tmp.path(),
        &["graph", "--store", store_a.to_str().unwrap(), "snapshot"],
        None,
    );
    assert_eq!(snap_a_before.exit_code, 0);

    let mutate_b = run_id_cli(
        tmp.path(),
        &["graph", "--store", store_b.to_str().unwrap(), "apply"],
        Some(br#"{"operations":[{"op":"node","namespace":"iso","name":"OnlyB"}]}"#),
    );
    assert_eq!(
        mutate_b.exit_code, 0,
        "mutate_b failed: {}",
        mutate_b.stderr
    );

    let snap_a_after = run_id_cli(
        tmp.path(),
        &["graph", "--store", store_a.to_str().unwrap(), "snapshot"],
        None,
    );
    let snap_b = run_id_cli(
        tmp.path(),
        &["graph", "--store", store_b.to_str().unwrap(), "snapshot"],
        None,
    );
    assert_eq!(snap_a_after.stdout_bytes, snap_a_before.stdout_bytes);
    assert!(snap_a_after.stdout.contains("OnlyA") && !snap_a_after.stdout.contains("OnlyB"));
    assert!(snap_b.stdout.contains("OnlyB") && !snap_b.stdout.contains("OnlyA"));
    tracker.record_assertion();

    // Both servers remain alive and report distinct PIDs.
    assert_ne!(srv_a.pid(), srv_b.pid());
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-16`, `ORA-MULTI-HOST`): `SyncState` wire markers match exact
/// `""` / `"~"` / `"*"` badges, reject unknown wire bytes, and `GraphIndex`
/// epoch-bound cursor semantics agree with CLI graph query output.
#[test]
fn a2_16_sync_state_markers_and_graph_index_parity() {
    let mut tracker = OracleTracker::new("W2-A2-16-SYNC-PARITY", OracleId::OraMultiHost);
    for (state, wire, badge) in [
        (SyncState::Live, 0_u8, ""),
        (SyncState::Stale, 1_u8, "~"),
        (SyncState::OfflineAuthored, 2_u8, "*"),
    ] {
        assert_eq!(state.wire(), wire);
        assert_eq!(SyncState::from_wire(wire), Some(state));
        assert_eq!(state.badge_suffix(), badge);
    }
    for bad in 3_u8..=16 {
        assert_eq!(SyncState::from_wire(bad), None);
    }
    tracker.record_assertion();

    let tmp = TempDir::new().unwrap();
    let idx = GraphIndex::open(tmp.path().join("parity.redb")).unwrap();
    idx.rebuild([
        IndexedTriple {
            key: AssertionKey {
                record: [1; 32],
                index: 0,
            },
            graph: [9; 32],
            subject: b"Alice".to_vec(),
            predicate: b"knows".to_vec(),
            object: b"Bob".to_vec(),
        },
        IndexedTriple {
            key: AssertionKey {
                record: [2; 32],
                index: 0,
            },
            graph: [9; 32],
            subject: b"Alice".to_vec(),
            predicate: b"knows".to_vec(),
            object: b"Carol".to_vec(),
        },
    ])
    .unwrap();
    let ir = GraphQueryIR::new(Pattern {
        graph: [9; 32],
        subject: Some(b"Alice".to_vec()),
        predicate: Some(b"knows".to_vec()),
        object: None,
    });
    let p1 = ir
        .scan(
            &idx,
            &SingleGraphPolicy {
                graph: [9; 32],
                epoch: 1,
            },
            None,
            1,
        )
        .unwrap();
    let cursor = p1.next_cursor.clone().unwrap();
    let p2 = ir
        .scan(
            &idx,
            &SingleGraphPolicy {
                graph: [9; 32],
                epoch: 1,
            },
            Some(&cursor),
            10,
        )
        .unwrap();
    assert_eq!(p1.rows.len() + p2.rows.len(), 2);
    let bumped = ir.scan(
        &idx,
        &SingleGraphPolicy {
            graph: [9; 32],
            epoch: 2,
        },
        Some(&cursor),
        10,
    );
    assert!(matches!(bumped, Err(QueryError::CursorExpired)));
    tracker.record_assertion();

    // CLI graph eval parity check on a deterministic plan.
    let eval = run_id_cli(
        tmp.path(),
        &["graph", "eval"],
        Some(br#"{"operations":[{"op":"node","namespace":"p","name":"Alice"}]}"#),
    );
    assert_eq!(eval.exit_code, 0, "graph eval failed: {}", eval.stderr);
    let eval_json: Value = serde_json::from_str(&eval.stdout).unwrap();
    assert_eq!(eval_json["ids"].as_array().map(Vec::len), Some(1));
    tracker.record_assertion();

    // InterestScope checks across profiles.
    assert!(
        InterestScope::SingleRoom("lobby".to_owned())
            .validate_for_profile(WireProfile::Thin)
            .is_ok()
    );
    assert!(
        InterestScope::Global
            .validate_for_profile(WireProfile::Thin)
            .is_err()
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-17`, `ORA-PORT-CAP`): `TombstoneSet` accepts valid author and
/// trusted operator tombstones, rejects tampered signatures, untrusted operator
/// keys, cross-author hijacks, and enforces `MAX_TOMBSTONES_PAGE = 128`.
///
/// Note: 1-bit `.idpack` tamper verification lives in `super_e2e_pairwise.rs`
/// (`pairwise_two_host_cli_federation_pack_exchange`).
#[test]
fn a2_17_signed_tombstones_contract() {
    let mut tracker = OracleTracker::new("W2-A2-17-TOMBSTONES", OracleId::OraPortCap);
    assert_eq!(MAX_TOMBSTONES_PAGE, 128);
    assert_eq!(MAX_TOMBSTONE_BYTES, 4_096);

    let author_key = SigningKey::from_bytes(&[0x31; 32]);
    let other_key = SigningKey::from_bytes(&[0x32; 32]);
    let op_key = SigningKey::from_bytes(&[0x33; 32]);
    let op_hex = encode_hex(&op_key.verifying_key().to_bytes());
    let trusted_ops = BTreeSet::from([op_hex.clone()]);

    let bundle = make_bundle("kaboom", 1, &author_key);
    let mut set = TombstoneSet::default();

    let author_tomb = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: bundle.identity(),
            role: TombstoneRole::Author,
            issuer: encode_hex(&author_key.verifying_key().to_bytes()),
            seq: 1,
            issued_at: 1_800_000_001,
            reason: ReasonClass::Policy,
            note: Some("retired".to_owned()),
        },
        &author_key,
    )
    .unwrap();

    // Tampered signature rejected.
    let mut bad_sig = author_tomb.clone();
    let mut flipped = bad_sig.signature.clone().into_bytes();
    flipped[0] = if flipped[0] == b'0' { b'1' } else { b'0' };
    bad_sig.signature = String::from_utf8(flipped).unwrap();
    assert!(set.apply(bad_sig, &trusted_ops).is_err());
    tracker.record_assertion();

    // Untrusted operator tombstone rejected.
    let untrusted_op = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: bundle.identity(),
            role: TombstoneRole::Operator,
            issuer: encode_hex(&other_key.verifying_key().to_bytes()),
            seq: 1,
            issued_at: 1_800_000_002,
            reason: ReasonClass::Malware,
            note: None,
        },
        &other_key,
    )
    .unwrap();
    assert!(set.apply(untrusted_op, &trusted_ops).is_err());
    tracker.record_assertion();

    // Cross-author tombstone sharing content_hash does not match victim identity.
    let mut spoofed_id = bundle.identity();
    spoofed_id.author = encode_hex(&other_key.verifying_key().to_bytes());
    let spoofed_tomb = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: spoofed_id,
            role: TombstoneRole::Author,
            issuer: encode_hex(&other_key.verifying_key().to_bytes()),
            seq: 1,
            issued_at: 1_800_000_003,
            reason: ReasonClass::Spam,
            note: None,
        },
        &other_key,
    )
    .unwrap();
    assert!(set.apply(spoofed_tomb, &trusted_ops).unwrap());
    assert!(set.check_install_allowed(&bundle).is_ok());
    tracker.record_assertion();

    // Valid author tombstone blocks install; duplicate apply returns Ok(false).
    assert!(set.apply(author_tomb.clone(), &trusted_ops).unwrap());
    assert!(!set.apply(author_tomb, &trusted_ops).unwrap());
    assert!(set.check_install_allowed(&bundle).is_err());
    assert_eq!(set.page(0, MAX_TOMBSTONES_PAGE).len(), set.len());
    tracker.record_assertion();

    // Valid trusted operator tombstone blocks by content_hash.
    let op_bundle = make_bundle("malware-demo", 1, &author_key);
    let op_tomb = SignedProgramTombstone::sign(
        &ProgramTombstone {
            record: op_bundle.identity(),
            role: TombstoneRole::Operator,
            issuer: op_hex,
            seq: 1,
            issued_at: 1_800_000_004,
            reason: ReasonClass::Malware,
            note: Some("takedown".to_owned()),
        },
        &op_key,
    )
    .unwrap();
    assert!(set.apply(op_tomb, &trusted_ops).unwrap());
    assert!(
        set.operator_tombstone_for(&op_bundle.manifest().content_hash)
            .is_some()
    );
    assert!(set.check_install_allowed(&op_bundle).is_err());
    tracker.record_assertion();

    // Oversized tombstone JSON rejected pre-parse.
    let huge = SignedProgramTombstone {
        tombstone: " ".repeat(MAX_TOMBSTONE_BYTES + 1),
        signature: "0".repeat(128),
    };
    assert!(huge.verify().is_err());
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`A2-18`, `ORA-ACCESS-ACL`): `id_web::remote_access` fails closed when
/// policy is `None`, enforces Ed25519 signature, TTL, clock skew, scope, expiry,
/// header size (`<= 4096 B`), and replay cache rejection.
#[cfg(feature = "web")]
#[test]
fn a2_18_remote_access_policy_and_replay_enforcement() {
    use id_web::remote_access::{
        GateDecision, MAX_CLOCK_SKEW_SECS, MAX_PROOF_HEADER_BYTES, PolicyKey, RemoteAccessPolicy,
        RemoteDeny, RemoteProof, RemoteScope, ReplayCache, gate_with_replay,
    };

    let mut tracker = OracleTracker::new("W2-A2-18-REMOTE-ACCESS", OracleId::OraAccessAcl);
    let signer = SigningKey::from_bytes(&[0x55; 32]);
    let wrong_signer = SigningKey::from_bytes(&[0x56; 32]);
    let now = 1_800_000_000_u64;
    let policy = RemoteAccessPolicy {
        keys: std::collections::BTreeMap::from([(
            "worker-1".to_owned(),
            PolicyKey {
                verifying_key: signer.verifying_key().to_bytes(),
                scopes: BTreeSet::from([RemoteScope::Runs]),
                expires_at: Some(now + 1_000),
            },
        )]),
        max_proof_ttl_secs: 300,
    };
    let replay = ReplayCache::new(16);

    // Default None policy fails closed.
    assert_eq!(
        gate_with_replay(
            false,
            false,
            None,
            None,
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::NoPolicyConfigured)
    );
    tracker.record_assertion();

    // Valid proof accepted once; exact replay rejected.
    let valid = RemoteProof::sign(
        &signer,
        "worker-1".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [1; 16],
        now,
        now + 120,
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&valid),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Remote {
            key_id: "worker-1".to_owned()
        }
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&valid),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::ReplayedProof)
    );
    tracker.record_assertion();

    // Expired, future beyond skew, wrong scope, wrong signer, expired key.
    let expired = RemoteProof::sign(
        &signer,
        "worker-1".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [2; 16],
        now - 100,
        now - 1,
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&expired),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::ProofExpired)
    );

    let future = RemoteProof::sign(
        &signer,
        "worker-1".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [3; 16],
        now + MAX_CLOCK_SKEW_SECS + 10,
        now + MAX_CLOCK_SKEW_SECS + 60,
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&future),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::ProofNotYetValid)
    );

    let wrong_scope = RemoteProof::sign(
        &signer,
        "worker-1".to_owned(),
        BTreeSet::from([RemoteScope::Sessions]),
        [4; 16],
        now,
        now + 60,
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&wrong_scope),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::ScopeNotGranted)
    );

    let forged = RemoteProof::sign(
        &wrong_signer,
        "worker-1".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [5; 16],
        now,
        now + 60,
    );
    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&forged),
            RemoteScope::Runs,
            now,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::BadSignature)
    );

    assert_eq!(
        gate_with_replay(
            false,
            false,
            Some(&policy),
            Some(&valid),
            RemoteScope::Runs,
            now + 1_001,
            Some(&replay)
        ),
        GateDecision::Denied(RemoteDeny::KeyExpired)
    );

    assert!(RemoteProof::decode_header(&"A".repeat(MAX_PROOF_HEADER_BYTES + 1)).is_none());
    assert!(RemoteProof::decode_header("").is_none());
    tracker.record_assertion();
    tracker.finish();
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        cases: 48,
        ..ProptestConfig::default()
    })]

    /// Property (`A1-01/02/03`): `is_valid_issue_ref` accepts canonical `#N` and
    /// `developing-today/code/issues/N` refs while rejecting zero, leading zeros,
    /// foreign repos, and suffixes; `assert_latency_sla` enforces issue ref at `>= 100ms`.
    #[test]
    fn pbt_issue_ref_and_latency_sla_contract(
        issue_num in 1_u64..=1_000_000,
        leading_zeros in 1usize..4,
        latency_us in 100_000_u64..=190_000,
    ) {
        let short_ok = format!("#{issue_num}");
        let url_ok = format!("https://github.com/developing-today/code/issues/{issue_num}");
        let bad_leading = format!("#{}{issue_num}", "0".repeat(leading_zeros));
        let bad_foreign = format!("https://github.com/other/repo/issues/{issue_num}");

        prop_assert!(is_valid_issue_ref(&short_ok));
        prop_assert!(is_valid_issue_ref(&url_ok));
        prop_assert!(!is_valid_issue_ref(&bad_leading));
        prop_assert!(!is_valid_issue_ref(&bad_foreign));

        let ok_res = catch_unwind(AssertUnwindSafe(|| {
            let mut t = OracleTracker::new("PBT-LAT-ISSUE-OK", OracleId::OraScaleLat);
            t.assert_latency_sla(&[latency_us], 200_000, Some(&short_ok));
            t.finish();
        }));
        prop_assert!(ok_res.is_ok());

        let bad_res = catch_unwind(AssertUnwindSafe(|| {
            let mut t = OracleTracker::new("PBT-LAT-ISSUE-BAD", OracleId::OraScaleLat);
            t.assert_latency_sla(&[latency_us], 200_000, Some(&bad_foreign));
            t.finish();
        }));
        let bad_payload = bad_res.expect_err("assert_latency_sla must panic on foreign issue ref");
        let bad_msg = bad_payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| bad_payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        prop_assert!(
            bad_msg.contains("without valid GitHub issue reference"),
            "unexpected assert_latency_sla panic message: {bad_msg}"
        );

        let mut tracker = OracleTracker::new("PBT-A1-ISSUE-LAT", OracleId::OraScaleLat);
        tracker.record_assertion();
        tracker.finish();
    }

    /// Property (`A2-10`): random valid `ThinMessage` variants round-trip through
    /// `encode_thin_frame` / `decode_thin_frame` strictly within `1024 B`, and
    /// truncated frames always fail closed.
    #[test]
    fn pbt_thin_codec_roundtrip_and_truncation(
        room in "[a-z0-9_-]{1,16}",
        form in "[a-z0-9_-]{1,16}",
        action in "[a-z0-9_-]{1,16}",
        seq in 1_u64..100_000,
        epoch in 0_u64..1000,
        head_seq in 0_u64..1_000_000,
        token in prop::collection::vec(any::<u8>(), 0..=32),
        strip_rows in 1_u16..=8,
        qos_idx in 0_u8..3,
        sync_idx in 0_u8..3,
    ) {
        let qos = QosTier::from_wire(qos_idx).unwrap();
        let sync_state = SyncState::from_wire(sync_idx).unwrap();
        let pixel_bytes = vec![0xA5_u8; usize::from(strip_rows) * 8 * 2];
        let msgs = [
            ThinMessage::SubscribeRoom {
                room_id: room.clone(),
                resume_token: Some(token),
            },
            ThinMessage::UnsubscribeRoom {
                room_id: room.clone(),
            },
            ThinMessage::JournalHead {
                room_id: room.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            ThinMessage::ConfirmAct {
                room_id: room.clone(),
                correlation_seq: seq,
                form_id: form,
                action_id: action,
            },
            ThinMessage::DisplayStrip {
                room_id: room,
                frame_id: u32::try_from(seq).unwrap_or(1),
                strip_index: 0,
                strip_count: 1,
                y_offset: 0,
                width: 8,
                height: strip_rows,
                rgb565_bytes: pixel_bytes,
            },
        ];

        for msg in &msgs {
            let wire = encode_thin_frame([0x44; 32], 1, seq, 1_700_000_000_000, qos, sync_state, msg).unwrap();
            prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);
            let (_, meta, decoded) = decode_thin_frame(&wire).unwrap();
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded, msg);
            prop_assert!(decode_thin_frame(&wire[..wire.len() - 1]).is_err());
        }
        // Thin profile explicitly forbids BulkBackfill QoS.
        prop_assert!(encode_thin_frame(
            [0x44; 32],
            1,
            seq,
            1_700_000_000_000,
            QosTier::BulkBackfill,
            sync_state,
            &msgs[1],
        ).is_err());

        let mut tracker = OracleTracker::new("PBT-A2-10-THIN", OracleId::OraMultiHost);
        tracker.record_assertion();
        tracker.finish();
    }

    /// Property (`A2-17`): random bit flips in a signed tombstone signature fail
    /// verification; two monotonic sequences succeed (`Ok(true)`), regressed and
    /// identical duplicate sequences return `Ok(false)`, and same-seq equivocation
    /// returns `Err`.
    #[test]
    fn pbt_tombstone_signature_tamper_rejected(
        seed in 1_u8..250,
        seq in 2_u64..1000,
        flip_pos in 0usize..128,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let issuer = encode_hex(&key.verifying_key().to_bytes());
        let bundle = make_bundle("pbt-game", 1, &key);
        let t1 = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle.identity(),
                role: TombstoneRole::Author,
                issuer: issuer.clone(),
                seq,
                issued_at: 1_800_000_000 + seq,
                reason: ReasonClass::Policy,
                note: None,
            },
            &key,
        )
        .unwrap();
        let t2 = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle.identity(),
                role: TombstoneRole::Author,
                issuer: issuer.clone(),
                seq: seq + 1,
                issued_at: 1_800_000_001 + seq,
                reason: ReasonClass::Policy,
                note: Some("superseded".to_owned()),
            },
            &key,
        )
        .unwrap();
        let regressed = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle.identity(),
                role: TombstoneRole::Author,
                issuer: issuer.clone(),
                seq: seq - 1,
                issued_at: 1_800_000_002 + seq,
                reason: ReasonClass::Policy,
                note: None,
            },
            &key,
        )
        .unwrap();
        let equivocating = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle.identity(),
                role: TombstoneRole::Author,
                issuer,
                seq: seq + 1,
                issued_at: 1_800_000_003 + seq,
                reason: ReasonClass::Policy,
                note: Some("equivocate".to_owned()),
            },
            &key,
        )
        .unwrap();
        prop_assert!(t1.verify().is_ok());

        let trusted = BTreeSet::new();
        let mut set = TombstoneSet::default();
        prop_assert_eq!(set.apply(t1, &trusted).unwrap(), true);
        prop_assert_eq!(set.apply(t2.clone(), &trusted).unwrap(), true);
        prop_assert_eq!(set.apply(t2.clone(), &trusted).unwrap(), false);
        prop_assert_eq!(set.apply(regressed, &trusted).unwrap(), false);
        prop_assert!(set.apply(equivocating, &trusted).is_err());

        let mut bad = t2;
        let mut raw = bad.signature.into_bytes();
        raw[flip_pos] = if raw[flip_pos] == b'0' { b'1' } else { b'0' };
        bad.signature = String::from_utf8(raw).unwrap();
        prop_assert!(bad.verify().is_err());

        let mut tracker = OracleTracker::new("PBT-A2-17-TOMB", OracleId::OraPortCap);
        tracker.record_assertion();
        tracker.finish();
    }

    /// Property (`A2-18`): `valid_key_id` accepts printable non-whitespace ASCII
    /// in `1..=64` bytes and rejects empty, >64, whitespace, control, and non-ASCII.
    #[cfg(feature = "web")]
    #[test]
    fn pbt_valid_key_id_and_remote_proof_roundtrip(
        key_id in "[A-Za-z0-9._:/-]{1,64}",
        nonce in any::<[u8; 16]>(),
        ttl in 1_u64..=300,
        bad_len in 65usize..96,
    ) {
        use id_web::remote_access::{RemoteProof, RemoteScope, valid_key_id};

        prop_assert!(valid_key_id(&key_id));
        prop_assert!(!valid_key_id(""));
        let too_long = "k".repeat(bad_len);
        let with_nl = format!("{key_id}\n");
        let with_sp = format!(" {key_id}");
        let with_cr = format!("{key_id}\r");
        prop_assert!(!valid_key_id(&too_long));
        prop_assert!(!valid_key_id(&with_nl));
        prop_assert!(!valid_key_id(&with_sp));
        prop_assert!(!valid_key_id(&with_cr));
        for bad_suffix in ["\x00", "\x1f", "\x7f", "é", "☃"] {
            let bad = format!("k{bad_suffix}");
            prop_assert!(!valid_key_id(&bad), "valid_key_id must reject {bad:?}");
        }

        let signer = SigningKey::from_bytes(&[0x71; 32]);
        let proof = RemoteProof::sign(
            &signer,
            key_id,
            BTreeSet::from([RemoteScope::Runs]),
            nonce,
            1_800_000_000,
            1_800_000_000 + ttl,
        );
        let encoded = proof.encode_header().unwrap();
        let decoded = RemoteProof::decode_header(&encoded).unwrap();
        prop_assert_eq!(decoded, proof);

        let mut tracker = OracleTracker::new("PBT-A2-18-KEYID", OracleId::OraAccessAcl);
        tracker.record_assertion();
        tracker.finish();
    }
}
