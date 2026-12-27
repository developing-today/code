//! Cross-module property-based tests for `lock_diff` and `http_request`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:00:49Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:00:49-06:00
//! - Randomization seed: Gemini|2026-12-27T13:00:49Z|2026-12-27T07:00:49-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::http_request::{
    HTTP_REQUEST_CAP, HostHeaderBinding, HttpMethod, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    bindings_for, filter_response_headers, validate_host_header_bindings, validate_http_request,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;
use serde_json::json;

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn lock_expr_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        Just(LockExpr::Role("member".to_owned())),
        Just(LockExpr::Role("moderator".to_owned())),
        Just(LockExpr::Tag("verified".to_owned())),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("verified".to_owned()),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Role("moderator".to_owned()),
        ])),
    ]
}

fn domain_locks_strategy() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(verb_strategy(), lock_expr_strategy(), 0..=5)
}

fn sample_probes() -> Vec<AdmissionFacts> {
    let mut member_roles = BTreeSet::new();
    member_roles.insert("member".to_owned());

    let mut mod_roles = BTreeSet::new();
    mod_roles.insert("moderator".to_owned());

    let mut verified_tags = BTreeSet::new();
    verified_tags.insert("verified".to_owned());

    vec![
        AdmissionFacts {
            agent: [1u8; 32],
            keys: BTreeSet::new(),
            roles: BTreeSet::new(),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        },
        AdmissionFacts {
            agent: [2u8; 32],
            keys: BTreeSet::new(),
            roles: member_roles.clone(),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        },
        AdmissionFacts {
            agent: [3u8; 32],
            keys: BTreeSet::new(),
            roles: member_roles,
            tags: verified_tags,
            members: BTreeSet::new(),
            scopes: None,
        },
        AdmissionFacts {
            agent: [4u8; 32],
            keys: BTreeSet::new(),
            roles: mod_roles,
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        },
    ]
}

proptest! {
    #[test]
    fn diff_locks_reflexive_antisymmetric_and_sorted(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strictly ordered by Verb.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (LockChange::Added { nodes, depth, .. }, LockChange::Removed { nodes: rn, depth: rd, .. })
                | (LockChange::Removed { nodes, depth, .. }, LockChange::Added { nodes: rn, depth: rd, .. }) => {
                    prop_assert_eq!(nodes, rn);
                    prop_assert_eq!(depth, rd);
                }
                (
                    LockChange::Changed {
                        before_nodes,
                        after_nodes,
                        before_depth,
                        after_depth,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: r_bn,
                        after_nodes: r_an,
                        before_depth: r_bd,
                        after_depth: r_ad,
                        ..
                    },
                ) => {
                    prop_assert_eq!(before_nodes, r_an);
                    prop_assert_eq!(after_nodes, r_bn);
                    prop_assert_eq!(before_depth, r_ad);
                    prop_assert_eq!(after_depth, r_bd);
                }
                _ => prop_assert!(false, "unexpected asymmetric LockChange pair"),
            }
        }
    }

    #[test]
    fn assess_effect_symmetry_and_lock_or_pass_contract(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
        verb in verb_strategy(),
    ) {
        let probes = sample_probes();
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
        prop_assert_eq!(fwd.is_neutral(), matches!(fwd, LockEffect::Neutral));
        prop_assert_eq!(fwd.is_widening(), matches!(fwd, LockEffect::Widens | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_narrowing(), matches!(fwd, LockEffect::Narrows | LockEffect::Mixed));

        let fallback = lock_or_pass(&before, verb);
        if let Some(existing) = before.get(&verb) {
            prop_assert_eq!(&fallback, existing);
        } else {
            prop_assert_eq!(fallback, LockExpr::Const(true));
        }
    }

    #[test]
    fn http_method_parse_and_validate_http_request_laws(
        method_idx in 0usize..5usize,
        lowercase in any::<bool>(),
        header_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        body_text in "[a-z0-9 ]{1,32}",
    ) {
        prop_assert_eq!(HTTP_REQUEST_CAP, "http.request");
        let methods = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let method = methods[method_idx];
        let wire = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&wire).unwrap(), method);
        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));
        prop_assert_eq!(method.idempotent(), !matches!(method, HttpMethod::Post | HttpMethod::Patch));

        let safe_header = SAFE_REQUEST_HEADERS[header_idx];
        let mut headers = BTreeMap::new();
        headers.insert(safe_header.to_ascii_uppercase(), "application/json".to_owned());

        let args = json!({
            "url": "https://api.example.com/v1/items",
            "method": wire,
            "headers": headers,
            "body": body_text,
        });
        let validated = validate_http_request(&args);
        if method.allows_body() {
            let req = validated.unwrap();
            prop_assert_eq!(req.method, method);
            prop_assert_eq!(req.host, "api.example.com");
            prop_assert_eq!(req.headers.len(), 1);
            prop_assert_eq!(req.headers[0].0.as_str(), safe_header);
        } else {
            prop_assert!(validated.is_err());
        }

        // Credential headers are always rejected at request validation.
        let cred_args = json!({
            "url": "https://api.example.com/v1/items",
            "method": "GET",
            "headers": { "Authorization": "Bearer secret" }
        });
        prop_assert!(validate_http_request(&cred_args).is_err());
    }

    #[test]
    fn host_header_bindings_isolate_hosts_and_filter_response_headers(
        resp_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        secret_suffix in "[a-z0-9_]{2,12}",
    ) {
        let bindings = vec![HostHeaderBinding {
            entry: "API.EXAMPLE.COM".to_owned(),
            header: "X-API-KEY".to_owned(),
            secret: format!("tok_{secret_suffix}"),
        }];
        let checked = validate_host_header_bindings(&bindings).unwrap();
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(checked[0].header.as_str(), "x-api-key");

        // Admits exact host, never leaks to another host.
        let matched = bindings_for(&checked, "https://api.example.com/v1/data");
        prop_assert_eq!(matched.len(), 1);
        let leaked = bindings_for(&checked, "https://other.example.com/v1/data");
        prop_assert!(leaked.is_empty());

        // Response header filter keeps safe headers lowercased and drops unsafe ones.
        let safe_resp = SAFE_RESPONSE_HEADERS[resp_idx];
        let raw_headers = vec![
            (safe_resp, b"ok-value".as_slice()),
            ("set-cookie", b"session=secret".as_slice()),
        ];
        let filtered = filter_response_headers(raw_headers);
        prop_assert_eq!(filtered.get(safe_resp).map(String::as_str), Some("ok-value"));
        prop_assert!(!filtered.contains_key("set-cookie"));
    }
}
