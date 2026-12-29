//! Cross-module property-based tests for `portal`, `http_request`, and
//! `world_caps` purity classification (`085406z`).

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_SECRET_NAME_BYTES, SAFE_REQUEST_HEADERS,
    SAFE_RESPONSE_HEADERS, bindings_for, filter_response_headers, http_request_result_value,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    ImpurityKind, MAX_EVENT_BYTES, PROVIDER_REGISTRY, PurityClass, PurityLevel,
    derive_purity_level, min_purity_level_for_known_provider, result_event,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,15}".prop_map(|s| s)
}

fn arb_grant_state() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #[test]
    fn portal_mutual_grant_matrix_and_revocation_precedence(
        from_world in arb_world_id(),
        to_world in arb_world_id(),
        sender_state in arb_grant_state(),
        receiver_state in arb_grant_state(),
        message_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 2048),
    ) {
        let mut sender_grants = PortalGrants::new();
        let mut receiver_grants = PortalGrants::new();
        sender_grants.restore_state(&to_world, sender_state);
        receiver_grants.restore_state(&from_world, receiver_state);

        let res = check_portal_message(
            &sender_grants,
            &receiver_grants,
            &from_world,
            &to_world,
            message_bytes,
        );

        if from_world == to_world {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::SenderNotGranted { peer: to_world.clone() })
            );
        } else {
            match (sender_state, receiver_state) {
                (None, _) => {
                    prop_assert_eq!(
                        res,
                        Err(PortalRefusal::SenderNotGranted { peer: to_world.clone() })
                    );
                }
                (Some(PortalGrantState::Revoked), _) => {
                    prop_assert_eq!(
                        res,
                        Err(PortalRefusal::SenderRevoked { peer: to_world.clone() })
                    );
                }
                (Some(PortalGrantState::Granted), None) => {
                    prop_assert_eq!(
                        res,
                        Err(PortalRefusal::PeerNotGranted { peer: from_world.clone() })
                    );
                }
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                    prop_assert_eq!(
                        res,
                        Err(PortalRefusal::PeerRevoked { peer: from_world.clone() })
                    );
                }
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                    if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                        let expected = PortalRefusal::MessageTooLarge {
                            bytes: message_bytes,
                            max: MAX_PORTAL_MESSAGE_BYTES,
                        };
                        prop_assert_eq!(res.as_ref(), Err(&expected));
                        let audit = audit_for_refusal(
                            PORTAL_SEND_ACTION,
                            &expected,
                            &from_world,
                            &to_world,
                            message_bytes,
                        );
                        prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
                        prop_assert_eq!(audit.outcome, "refused");
                        prop_assert_eq!(
                            audit.parameters.get("refusal").and_then(serde_json::Value::as_str),
                            Some("portal.message_too_large")
                        );
                    } else {
                        prop_assert_eq!(res, Ok(()));
                        let send_audit = audit_for_send(&from_world, &to_world, message_bytes);
                        let deliver_audit = audit_for_deliver(&from_world, &to_world, message_bytes);
                        prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
                        prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
                        prop_assert_eq!(send_audit.outcome, "accepted");
                        prop_assert_eq!(deliver_audit.outcome, "accepted");
                        prop_assert_eq!(send_audit.parameters, deliver_audit.parameters);
                    }
                }
            }
        }

        // Verify revoke() transition semantics and restore_state(None) cleanup.
        let revoked_first = sender_grants.revoke(&to_world);
        prop_assert_eq!(revoked_first, sender_state == Some(PortalGrantState::Granted));
        prop_assert!(!sender_grants.revoke(&to_world));
        prop_assert!(!sender_grants.allows(&to_world));
        sender_grants.restore_state(&to_world, None);
        prop_assert_eq!(sender_grants.state(&to_world), None);
    }

    #[test]
    fn portal_rate_window_quota_reset_and_monotonicity(
        start_ms in 0u64..=(u64::MAX - PORTAL_RATE_WINDOW_MS.saturating_mul(2)),
        extra_attempts in 1u32..=40u32,
        backward_delta in 1u64..=10_000u64,
    ) {
        let mut window = PortalRateWindow::new();
        for idx in 0..PORTAL_RATE_LIMIT {
            let ts = start_ms + u64::from(idx);
            prop_assert_eq!(window.admit(ts), Ok(()));
            prop_assert_eq!(window.admitted(), idx + 1);
        }

        // Excess attempts inside the same window are refused without changing admitted().
        let within_window_ts = start_ms + (PORTAL_RATE_WINDOW_MS - 1);
        for _ in 0..extra_attempts {
            let err = window.admit(within_window_ts);
            prop_assert_eq!(
                err,
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        }

        // Backward clock jitter inside an exhausted window never resets quota.
        let backward_ts = start_ms.saturating_sub(backward_delta);
        prop_assert!(window.admit(backward_ts).is_err());
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        // Reaching start_ms + PORTAL_RATE_WINDOW_MS resets the window cleanly.
        let next_window_ts = start_ms + PORTAL_RATE_WINDOW_MS;
        prop_assert_eq!(window.admit(next_window_ts), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn http_request_method_headers_and_body_validation(
        method in arb_http_method(),
        lowercase_method in any::<bool>(),
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        body_len in prop_oneof![
            Just(0usize),
            Just(1usize),
            Just(MAX_HTTP_REQUEST_BODY_BYTES),
            Just(MAX_HTTP_REQUEST_BODY_BYTES + 1),
        ],
    ) {
        let method_str = if lowercase_method {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        let header_name = SAFE_REQUEST_HEADERS[safe_idx].to_ascii_uppercase();
        let body = "a".repeat(body_len);
        let args = json!({
            "url": "https://Api.Example.COM/v2/items",
            "method": method_str,
            "headers": {
                header_name: "application/json",
            },
            "body": body,
        });

        let res = validate_http_request(&args);
        if body_len > 0 && !method.allows_body() {
            match res {
                Err(err) => prop_assert_eq!(err.reason().map(String::as_str), Some("body_not_allowed")),
                Ok(_) => prop_assert!(false, "GET with body must be rejected"),
            }
        } else if body_len > MAX_HTTP_REQUEST_BODY_BYTES {
            match res {
                Err(err) => prop_assert_eq!(err.reason().map(String::as_str), Some("body_too_large")),
                Ok(_) => prop_assert!(false, "oversize body must be rejected"),
            }
        } else {
            match res {
                Ok(req) => {
                    prop_assert_eq!(req.method, method);
                    prop_assert_eq!(req.host, "api.example.com");
                    prop_assert_eq!(
                        req.headers,
                        vec![(SAFE_REQUEST_HEADERS[safe_idx].to_owned(), "application/json".to_owned())]
                    );
                    prop_assert_eq!(req.body.len(), body_len);
                }
                Err(err) => prop_assert!(false, "valid request failed: {err:?}"),
            }
        }

        // Duplicate header in different cases must always be refused.
        let lower_hdr = SAFE_REQUEST_HEADERS[safe_idx];
        let upper_hdr = lower_hdr.to_ascii_uppercase();
        let dup_args = json!({
            "url": "https://api.example.com/v2/items",
            "headers": {
                lower_hdr: "v1",
                upper_hdr: "v2",
            },
        });
        match validate_http_request(&dup_args) {
            Err(err) => prop_assert_eq!(err.reason().map(String::as_str), Some("duplicate_header")),
            Ok(_) => prop_assert!(false, "case-duplicate headers must be refused"),
        }
    }

    #[test]
    fn http_request_host_header_bindings_and_redirect_isolation(
        sub_a in "[a-z][a-z0-9]{1,8}",
        sub_b in "[a-z][a-z0-9]{1,8}",
        port_a in 1024u16..=60000u16,
        port_b in 1024u16..=60000u16,
        secret in "[a-z][a-z0-9._-]{1,20}",
    ) {
        prop_assume!(sub_a != sub_b);
        prop_assume!(port_a != port_b);

        let entry_a = format!("{sub_a}.example.com:{port_a}");
        let bindings = vec![HostHeaderBinding {
            entry: entry_a.clone(),
            header: "X-Api-Key".to_owned(),
            secret: secret.clone(),
        }];

        let validated = match validate_host_header_bindings(&bindings) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "valid binding rejected: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(validated.len(), 1);
        prop_assert_eq!(validated[0].header.as_str(), "x-api-key");

        let exact_url = format!("https://{sub_a}.example.com:{port_a}/v1");
        let wrong_port_url = format!("https://{sub_a}.example.com:{port_b}/v1");
        let wrong_host_url = format!("https://{sub_b}.example.com:{port_a}/v1");

        prop_assert_eq!(bindings_for(&validated, &exact_url).len(), 1);
        prop_assert!(bindings_for(&validated, &wrong_port_url).is_empty());
        prop_assert!(bindings_for(&validated, &wrong_host_url).is_empty());

        // Secret traversal names must always be rejected.
        for bad_secret in [".", "..", "../leak", "UPPER"] {
            let bad = vec![HostHeaderBinding {
                entry: entry_a.clone(),
                header: "authorization".to_owned(),
                secret: bad_secret.to_owned(),
            }];
            prop_assert!(validate_host_header_bindings(&bad).is_err());
        }
    }

    #[test]
    fn http_request_response_header_filtering_and_event_budget(
        safe_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        val_len in 1usize..=(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 64),
        body_len in prop_oneof![Just(0usize), Just(64usize), Just(1024usize), Just(MAX_EVENT_BYTES)],
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let upper_name = safe_name.to_ascii_uppercase();
        let val_bytes = vec![b'x'; val_len];

        let kept = filter_response_headers([
            (upper_name.as_str(), val_bytes.as_slice()),
            ("Set-Cookie", b"session=secret".as_slice()),
            ("x-unlisted", b"drop-me".as_slice()),
            ("etag", b"bad\r\nvalue".as_slice()),
        ]);

        prop_assert!(!kept.contains_key("set-cookie"));
        prop_assert!(!kept.contains_key("x-unlisted"));
        if val_len <= MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES {
            prop_assert_eq!(kept.get(safe_name).map(String::len), Some(val_len));
        } else {
            prop_assert!(!kept.contains_key(safe_name));
        }

        let body_b64 = "A".repeat(body_len);
        let res = http_request_result_value(
            "req-1",
            "https://api.example.com/v2",
            200,
            kept,
            &body_b64,
            body_len,
        );
        match res {
            Ok(val) => {
                let event = result_event("req-1", Ok(val));
                prop_assert!(event.len() <= MAX_EVENT_BYTES);
            }
            Err(err) => {
                prop_assert_eq!(err.reason().map(String::as_str), Some("response_too_large"));
            }
        }
    }

    #[test]
    fn purity_level_lattice_axioms_and_wire_roundtrip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Commutativity, associativity, idempotence, identity, absorbing top.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.ordinal() >= b.ordinal(), a >= b);
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.to_legacy_class().is_pure(), a == PurityLevel::L1Pure);

        // Wire name, Display, and serde JSON round-trip.
        let wire = a.wire_name();
        prop_assert_eq!(PurityLevel::from_wire_name(wire), Some(a));
        prop_assert_eq!(format!("{a}"), wire);
        if let Ok(encoded) = serde_json::to_string(&a) {
            let decoded: Result<PurityLevel, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(a));
        } else {
            prop_assert!(false, "PurityLevel serialization failed");
        }
    }

    #[test]
    fn purity_level_app_level_projection_and_fail_closed_registry(
        classes in proptest::collection::btree_set(arb_input_class(), 0..=5),
        outward in any::<bool>(),
        certified in any::<bool>(),
        unknown_name in "unregistered\\.[a-z0-9_]{1,16}",
    ) {
        let app = AppLevel {
            classes: classes.clone(),
            outward,
            certified,
        };
        let derived = PurityLevel::from_app_level(&app);
        if !certified {
            prop_assert_eq!(derived, PurityLevel::UnscopedImpure);
        } else {
            prop_assert!(derived.is_certified());
            if outward {
                prop_assert!(derived >= PurityLevel::L4GraphContained);
            }
            if classes.is_empty() && !outward {
                prop_assert_eq!(derived, PurityLevel::L1Pure);
            }
        }

        // Unknown / wildcard / dynamic names always fail closed.
        for name in [unknown_name.as_str(), "*", "<unknown>"] {
            prop_assert_eq!(
                min_purity_level_for_known_provider(name),
                PurityLevel::UnscopedImpure
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.min_purity_level_for_name(name),
                PurityLevel::UnscopedImpure
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.purity_for_name(name),
                PurityClass::Impure(ImpurityKind::Unknown)
            );
        }

        // Uncertified UsedCaps always fails closed to UnscopedImpure.
        let mut used = BTreeSet::new();
        used.insert("Key".to_owned());
        if let Ok(record) = UsedCaps::new(used, false, BTreeSet::new(), false, BTreeSet::new()) {
            prop_assert_eq!(
                derive_purity_level(&record, &PROVIDER_REGISTRY),
                PurityLevel::UnscopedImpure
            );
        }
    }
}

#[test]
fn http_request_and_purity_deterministic_boundaries() {
    // Disallowed methods and headers.
    for bad_method in ["HEAD", "OPTIONS", "TRACE", "CONNECT", ""] {
        let res = validate_http_request(&json!({
            "url": "https://api.example.com/v2",
            "method": bad_method,
        }));
        assert!(res.is_err());
    }

    // Too many headers and header value control chars.
    let mut too_many = BTreeMap::new();
    for i in 0..=MAX_HTTP_REQUEST_HEADERS {
        too_many.insert(format!("x-h-{i}"), "ok".to_owned());
    }
    let res = validate_http_request(&json!({
        "url": "https://api.example.com/v2",
        "headers": too_many,
    }));
    assert!(res.is_err());

    let crlf_res = validate_http_request(&json!({
        "url": "https://api.example.com/v2",
        "headers": {
            "accept": "text/plain\r\nX-Injected: 1",
        },
    }));
    assert!(crlf_res.is_err());

    let too_long_hdr = "z".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
    let long_hdr_res = validate_http_request(&json!({
        "url": "https://api.example.com/v2",
        "headers": {
            "accept": too_long_hdr,
        },
    }));
    assert!(long_hdr_res.is_err());

    // Secret name length boundary (> MAX_SECRET_NAME_BYTES).
    let overlong_secret = vec![HostHeaderBinding {
        entry: "api.example.com".to_owned(),
        header: "x-api-key".to_owned(),
        secret: "a".repeat(MAX_SECRET_NAME_BYTES + 1),
    }];
    assert!(validate_host_header_bindings(&overlong_secret).is_err());

    // Binding cap enforcement (> MAX_HOST_HEADER_BINDINGS).
    let mut bindings = Vec::new();
    for i in 0..=MAX_HOST_HEADER_BINDINGS {
        bindings.push(HostHeaderBinding {
            entry: format!("host-{i}.example.com"),
            header: "x-api-key".to_owned(),
            secret: format!("sec_{i}"),
        });
    }
    assert!(validate_host_header_bindings(&bindings).is_err());

    // Every registered provider's purity() and min_purity_level() stay consistent.
    for entry in PROVIDER_REGISTRY.entries() {
        let class = entry.purity();
        let level = entry.min_purity_level();
        assert_eq!(class.is_pure(), level == PurityLevel::L1Pure);
        assert_eq!(PROVIDER_REGISTRY.purity_for_name(entry.name), class);
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            level
        );
    }

    // Legacy wire alias "impure" maps to UnscopedImpure.
    assert_eq!(
        PurityLevel::from_wire_name("impure"),
        Some(PurityLevel::UnscopedImpure)
    );
    assert_eq!(PurityLevel::from_wire_name("not_a_level"), None);
}
