//! Cross-module property-based tests for `ws_connect` and `library_manifest`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T15:45:07Z
//! - Run timestamp (America/Chicago): 2026-12-27T09:45:07-06:00
//! - Randomization seed: Gemini|2026-12-27T15:45:07Z|2026-12-27T09:45:07-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::ws_connect::{
    MAX_WS_CLIENT_MESSAGE_BYTES, WS_CONNECT_CAP, WsPayload, validate_net_close, validate_net_send,
    validate_ws_close, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn ws_connect_url_send_close_and_net_send_invariants(
        host_label in "[a-z][a-z0-9]{1,10}",
        path_seg in "[a-z0-9]{1,8}",
        socket_id in 1u64..=10_000u64,
        msg in "[a-zA-Z0-9 _-]{1,64}",
    ) {
        let wss_url = format!("wss://{host_label}.example.com/{path_seg}");
        // ws entries use the host form, same as http.fetch entries (ws_entry_admits delegates to http_fetch_entry_admits).
        let entry = format!("{host_label}.example.com");
        prop_assert!(validate_ws_url(&wss_url).is_some());
        prop_assert!(ws_entry_admits(&entry, &wss_url));
        prop_assert!(!ws_entry_admits("other.example.com", &wss_url));
        let https_url = format!("https://{host_label}.example.com/{path_seg}");
        prop_assert!(validate_ws_url(&https_url).is_none());

        // ws.send requires exactly one of text or data.
        let sent = validate_ws_send(&json!({"socket": socket_id, "text": msg})).unwrap();
        prop_assert_eq!(sent.socket, socket_id);
        prop_assert_eq!(sent.payload, WsPayload::Text(msg));
        let missing_payload = json!({"socket": socket_id});
        prop_assert!(validate_ws_send(&missing_payload).is_err());
        let both_payloads = json!({"socket": socket_id, "text": "a", "data": "YQ=="});
        prop_assert!(validate_ws_send(&both_payloads).is_err());
        prop_assert_eq!(
            validate_ws_close(&json!({"socket": socket_id})).unwrap(),
            socket_id
        );

        // net.send accepts base64 and net.close returns the socket id.
        let (nsock, payload) =
            validate_net_send(&json!({"socket": socket_id, "data": "aGk="})).unwrap();
        prop_assert_eq!(nsock, socket_id);
        prop_assert_eq!(payload, "aGk=");
        prop_assert_eq!(
            validate_net_close(&json!({"socket": socket_id})).unwrap(),
            socket_id
        );
        prop_assert!(MAX_WS_CLIENT_MESSAGE_BYTES >= 64 * 1024);
    }

    #[test]
    fn library_manifest_parse_purity_pinning_and_ws_connect_declaration(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        // The catalog carries ws.connect at version 1; parse refuses pins that disagree with the catalog.
        pin_ver in Just(1u32),
        include_ws in any::<bool>(),
    ) {
        let manifest_text = if include_ws {
            format!(
                r#"
library "{lib_name}" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:deadbeef"
    license "MIT"
    platform {{
        requires "{WS_CONNECT_CAP}" version={pin_ver}
        requires "time.now"
    }}
}}
"#
            )
        } else {
            format!(
                r#"
library "{lib_name}" version="1.0.0" {{
    kind "dll-library"
    build-mode "dll"
    hash "blake3:deadbeef"
    license "MIT"
}}
"#
            )
        };

        let parsed = LibraryManifest::parse(&manifest_text).unwrap();
        prop_assert_eq!(parsed.name.as_str(), lib_name.as_str());
        if include_ws {
            prop_assert_eq!(parsed.kind, LibraryKind::SourceLibrary);
            prop_assert_eq!(parsed.build_mode, BuildMode::CompileIn);
            prop_assert!(!parsed.is_pure());
            prop_assert!(parsed.requires(WS_CONNECT_CAP));
            prop_assert_eq!(parsed.pinned_version(WS_CONNECT_CAP), Some(pin_ver));
            prop_assert_eq!(
                parsed.requirement_names(),
                BTreeSet::from([WS_CONNECT_CAP, "time.now"])
            );
            prop_assert!(!parsed.is_structurally_pure(&PROVIDER_REGISTRY));
        } else {
            prop_assert_eq!(parsed.kind, LibraryKind::DllLibrary);
            prop_assert_eq!(parsed.build_mode, BuildMode::Dll);
            prop_assert!(parsed.is_pure());
            prop_assert!(!parsed.requires(WS_CONNECT_CAP));
            prop_assert_eq!(parsed.pinned_version(WS_CONNECT_CAP), None);
            prop_assert!(parsed.is_structurally_pure(&PROVIDER_REGISTRY));
        }

        // Unknown capability names in library manifests always fail closed.
        let bogus = format!(
            r#"
library "{lib_name}" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:deadbeef"
    license "MIT"
    platform {{
        requires "not.a.real.cap"
    }}
}}
"#
        );
        prop_assert!(LibraryManifest::parse(&bogus).is_err());
    }
}
