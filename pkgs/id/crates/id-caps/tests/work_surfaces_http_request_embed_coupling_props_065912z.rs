#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `work_surfaces`, `http_request`, and `embed_coupling`
//! (`id-caps` audit batch `20261223-065912z`, Refs #4403, Refs #25105).

use id_caps::agent_delegation::AgentId;
use id_caps::embed_coupling::{CouplingDirection, EmbedChannel, EmbedKind};
use id_caps::http_request::{
    HttpMethod, MAX_HTTP_REQUEST_HEADERS, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    filter_response_headers, validate_http_request,
};
use id_caps::work_surfaces::{
    BoardDefinition, DEFAULT_RETAINED_CHANGES, MAX_DESCRIPTION_BYTES, MAX_DOCUMENT_BYTES,
    MAX_TITLE_BYTES, SurfaceActor, WorkSurfaces,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

fn arb_coupling_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

proptest! {
    #[test]
    fn http_method_parse_roundtrip_and_semantics(
        method in arb_http_method(),
        lowercase in any::<bool>(),
    ) {
        let raw = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        let parsed = HttpMethod::parse(&raw).expect("canonical method must parse");
        prop_assert_eq!(parsed, method);
        prop_assert_eq!(parsed.as_str(), method.as_str());
        if matches!(method, HttpMethod::Get) {
            prop_assert!(!method.allows_body());
            prop_assert!(method.idempotent());
        }
        if matches!(method, HttpMethod::Post | HttpMethod::Patch) {
            prop_assert!(method.allows_body());
            prop_assert!(!method.idempotent());
        }
    }

    #[test]
    fn http_request_rejects_unknown_methods(
        bad_method in "[A-Z]{1,12}".prop_filter("exclude valid verbs", |m| {
            !matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE")
        }),
    ) {
        prop_assert!(HttpMethod::parse(&bad_method).is_err());
        let args = json!({
            "method": bad_method,
            "url": "https://example.com/resource",
        });
        prop_assert!(validate_http_request(&args).is_err());
    }

    #[test]
    fn http_request_filter_response_headers_drops_sensitive_and_keeps_safe(
        safe_idx in 0..SAFE_RESPONSE_HEADERS.len(),
        safe_val in "[a-zA-Z0-9._-]{1,32}",
        secret_val in "[a-zA-Z0-9._-]{1,32}",
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let headers = vec![
            (safe_name.to_ascii_uppercase(), safe_val.clone()),
            ("Set-Cookie".to_owned(), secret_val.clone()),
            ("Authorization".to_owned(), secret_val),
        ];
        let filtered = filter_response_headers(
            headers.iter().map(|(k, v)| (k.as_str(), v.as_bytes())),
        );
        prop_assert_eq!(filtered.get(safe_name).map(String::as_str), Some(safe_val.as_str()));
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key("authorization"));
        prop_assert!(!SAFE_REQUEST_HEADERS.is_empty());
        prop_assert!(MAX_HTTP_REQUEST_HEADERS >= 1);
    }

    #[test]
    fn work_surfaces_owner_define_board_increments_revision_and_audits(
        world in "[a-z][a-z0-9_-]{1,20}",
        board_name in "[a-z][a-z0-9_-]{1,20}",
        owner_label in "[a-z][a-z0-9_-]{1,16}",
        now in 1u64..1_000_000u64,
    ) {
        let mut surfaces = WorkSurfaces::with_retention(world.clone(), DEFAULT_RETAINED_CHANGES);
        prop_assert_eq!(surfaces.world(), world.as_str());
        prop_assert_eq!(surfaces.revision(), 0);
        prop_assert!(MAX_TITLE_BYTES < MAX_DESCRIPTION_BYTES);
        prop_assert!(MAX_DESCRIPTION_BYTES < MAX_DOCUMENT_BYTES);

        let owner = SurfaceActor::owner(&owner_label);
        let rev = surfaces
            .define_board(&owner, BoardDefinition::starter(&board_name), now)
            .expect("owner defining starter board must succeed");
        prop_assert_eq!(rev, 1);
        prop_assert_eq!(surfaces.revision(), 1);
        prop_assert_eq!(surfaces.events().len(), 1);
    }

    #[test]
    fn work_surfaces_non_owner_define_board_is_refused_and_audited(
        world in "[a-z][a-z0-9_-]{1,20}",
        board_name in "[a-z][a-z0-9_-]{1,20}",
        agent_bytes in any::<[u8; 32]>(),
        role in "[a-z]{2,12}",
        now in 1u64..1_000_000u64,
    ) {
        let mut surfaces = WorkSurfaces::new(world);
        let agent = SurfaceActor::agent(AgentId(agent_bytes), &role);
        let err = surfaces
            .define_board(&agent, BoardDefinition::starter(&board_name), now)
            .expect_err("non-owner must not define board");
        prop_assert!(!err.code().is_empty());
        prop_assert_eq!(surfaces.revision(), 0);
        prop_assert_eq!(surfaces.events().len(), 1);
    }

    #[test]
    fn embed_coupling_direction_and_channel_invariants(
        name in "[a-z][a-z0-9_.-]{0,24}",
        dir in arb_coupling_direction(),
    ) {
        let ch = EmbedChannel::new(&name, dir);
        prop_assert_eq!(ch.name.as_str(), name.as_str());
        prop_assert_eq!(ch.direction, dir);
        let carries = dir.carries_host_data();
        prop_assert_eq!(
            carries,
            matches!(dir, CouplingDirection::HostToChild | CouplingDirection::Both)
        );
        prop_assert_ne!(EmbedKind::ViewportOnly, EmbedKind::DataCoupled);
    }
}
