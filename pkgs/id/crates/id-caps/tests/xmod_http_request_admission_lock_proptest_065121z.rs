//! Cross-module property-based tests for `id_caps::http_request` and
//! `id_caps::admission_lock`.
//!
//! Verifies outbound HTTP request validation, header/body/secret-binding
//! isolation, and `admission_lock` AST bounds, negation rules, key decoding,
//! and indirect reference cycle/hop limits.
//!
//! Refs #4403, #25105.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_NODES, NoLocks,
    Verb, decode_key_hex, scope_by_name, validate_lock, validate_references,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, SAFE_REQUEST_HEADERS,
    validate_host_header_bindings, validate_http_request,
};
use proptest::prelude::*;
use serde_json::json;

const VALID_SCOPES: [&str; 7] = [
    "join",
    "chat",
    "input",
    "delegate",
    "history",
    "builder",
    "moderator",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_http_requests_and_admission_locks_validate_cleanly(
        host_label in "[a-z0-9]{2,10}",
        method_idx in 0_usize..5_usize,
        body_len in 0_usize..=128_usize,
        scope_idx in 0_usize..VALID_SCOPES.len(),
        key_byte in 0_u8..=255_u8,
        role_name in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let methods = ["get", "post", "put", "patch", "delete"];
        let raw_method = methods[method_idx];
        let Ok(parsed_method) = HttpMethod::parse(raw_method) else {
            return Err(TestCaseError::fail("valid HTTP method must parse"));
        };
        prop_assert_eq!(parsed_method.as_str(), raw_method.to_ascii_uppercase());
        prop_assert_eq!(parsed_method.allows_body(), parsed_method != HttpMethod::Get);
        prop_assert_eq!(
            parsed_method.idempotent(),
            !matches!(parsed_method, HttpMethod::Post | HttpMethod::Patch)
        );

        let url = format!("https://{host_label}.example.com/api/v1");
        let body_opt = if parsed_method.allows_body() && body_len > 0 {
            Some("a".repeat(body_len))
        } else {
            None
        };
        let args = json!({
            "url": url,
            "method": raw_method,
            "headers": {
                "Accept": "application/json",
                "Content-Type": "application/json"
            },
            "body": body_opt,
        });
        let Ok(req) = validate_http_request(&args) else {
            return Err(TestCaseError::fail("valid http.request args must pass validation"));
        };
        prop_assert_eq!(req.method, parsed_method);
        prop_assert_eq!(req.headers.len(), 2);
        prop_assert_eq!(req.headers[0].0.as_str(), "accept");
        prop_assert_eq!(req.headers[1].0.as_str(), "content-type");

        // Admission lock with valid 64-hex key, valid scope, and negated world-held role.
        let key_hex = format!("{key_byte:02x}").repeat(32);
        let decoded = decode_key_hex(&key_hex);
        prop_assert_eq!(decoded, Some([key_byte; 32]));

        let scope_name = VALID_SCOPES[scope_idx];
        prop_assert!(scope_by_name(scope_name).is_some());

        let lock = LockExpr::AllOf(vec![
            LockExpr::Key(key_hex),
            LockExpr::Scope(scope_name.to_owned()),
            LockExpr::Not(Box::new(LockExpr::Role(role_name))),
        ]);
        prop_assert!(validate_lock(&lock).is_ok());
        let at = LockRef {
            domain: "room:lobby".to_owned(),
            verb: Verb::Enter,
        };
        prop_assert!(validate_references(&at, &lock, &NoLocks).is_ok());
    }

    #[test]
    fn http_request_rejection_paths_and_host_header_binding_disjointness(
        safe_idx in 0_usize..SAFE_REQUEST_HEADERS.len(),
        extra_body in 1_usize..=64_usize,
        bad_method in "(TRACE|CONNECT|OPTIONS|BREW)",
    ) {
        // Disallowed HTTP method.
        prop_assert!(HttpMethod::parse(&bad_method).is_err());

        // GET with non-empty body fails closed.
        let get_with_body = json!({
            "url": "https://api.example.com/items",
            "method": "GET",
            "body": "not-allowed"
        });
        prop_assert!(validate_http_request(&get_with_body).is_err());

        // Oversize POST body fails closed.
        let oversize_body = json!({
            "url": "https://api.example.com/items",
            "method": "POST",
            "body": "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + extra_body)
        });
        prop_assert!(validate_http_request(&oversize_body).is_err());

        // Unsafe header (authorization) is refused from program args.
        let unsafe_hdr = json!({
            "url": "https://api.example.com/items",
            "headers": {
                "Authorization": "Bearer secret"
            }
        });
        prop_assert!(validate_http_request(&unsafe_hdr).is_err());

        // Case-duplicate safe header is refused.
        let dup_hdr = json!({
            "url": "https://api.example.com/items",
            "headers": {
                "Accept": "application/json",
                "accept": "text/plain"
            }
        });
        prop_assert!(validate_http_request(&dup_hdr).is_err());

        // CRLF header injection is refused.
        let crlf_hdr = json!({
            "url": "https://api.example.com/items",
            "headers": {
                "Accept": "application/json\r\nX-Injected: 1"
            }
        });
        prop_assert!(validate_http_request(&crlf_hdr).is_err());

        // HostHeaderBinding cannot bind any header in SAFE_REQUEST_HEADERS.
        let safe_header = SAFE_REQUEST_HEADERS[safe_idx];
        let conflicting_binding = HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: safe_header.to_owned(),
            secret: "api_token".to_owned(),
        };
        prop_assert!(validate_host_header_bindings(&[conflicting_binding]).is_err());

        // Valid secret header binding succeeds, but duplicate (entry, header) fails.
        let valid_binding = HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "X-Api-Key".to_owned(),
            secret: "api_token".to_owned(),
        };
        let Ok(checked) = validate_host_header_bindings(std::slice::from_ref(&valid_binding)) else {
            return Err(TestCaseError::fail("valid host header binding must succeed"));
        };
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(checked[0].header.as_str(), "x-api-key");

        let dup_bindings = vec![
            valid_binding.clone(),
            HostHeaderBinding {
                entry: "api.example.com".to_owned(),
                header: "x-api-key".to_owned(),
                secret: "other_token".to_owned(),
            },
        ];
        prop_assert!(validate_host_header_bindings(&dup_bindings).is_err());
    }

    #[test]
    fn admission_lock_bounds_negation_and_cycle_fail_closed(
        bad_key in "[g-z]{8,64}",
        bad_scope in "[a-z]{10,16}",
        extra_nodes in 1_usize..=8_usize,
    ) {
        // Negating subject-presented Scope or indirect Lock is forbidden.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:a".to_owned(),
            verb: Verb::Enter,
        })));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        // Bad hex key and unknown scope fail closed.
        prop_assert!(matches!(
            validate_lock(&LockExpr::Key(bad_key)),
            Err(LockError::BadKey(_))
        ));
        prop_assert!(matches!(
            validate_lock(&LockExpr::Scope(bad_scope)),
            Err(LockError::UnknownScope(_))
        ));

        // Exceeding MAX_LOCK_DEPTH fails with TooDeep.
        let mut deep = LockExpr::Const(true);
        for _ in 0..MAX_LOCK_DEPTH {
            deep = LockExpr::AllOf(vec![deep]);
        }
        prop_assert!(deep.depth() > MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        // Exceeding MAX_LOCK_NODES fails with TooManyNodes.
        let wide = LockExpr::AnyOf(vec![LockExpr::Const(true); MAX_LOCK_NODES + extra_nodes]);
        prop_assert!(wide.node_count() > MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

        // Direct self-cycle fails with LockError::Cycle.
        let self_ref = LockRef {
            domain: "room:loop".to_owned(),
            verb: Verb::Speak,
        };
        let self_lock = LockExpr::Lock(self_ref.clone());
        prop_assert_eq!(
            validate_references(&self_ref, &self_lock, &NoLocks),
            Err(LockError::Cycle(self_ref))
        );

        // Indirect chain exceeding MAX_INDIRECT_HOPS fails with LockError::TooManyHops.
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for hop in 1..=(MAX_INDIRECT_HOPS + 1) {
            let from = LockRef {
                domain: format!("room:hop-{hop}"),
                verb: Verb::Enter,
            };
            let to = LockRef {
                domain: format!("room:hop-{}", hop + 1),
                verb: Verb::Enter,
            };
            resolver.insert(from, LockExpr::Lock(to));
        }
        let start = LockRef {
            domain: "room:hop-0".to_owned(),
            verb: Verb::Enter,
        };
        let entry_lock = LockExpr::Lock(LockRef {
            domain: "room:hop-1".to_owned(),
            verb: Verb::Enter,
        });
        prop_assert_eq!(
            validate_references(&start, &entry_lock, &resolver),
            Err(LockError::TooManyHops)
        );
    }
}
