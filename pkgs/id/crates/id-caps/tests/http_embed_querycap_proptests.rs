//! Property-based tests for `http_request`, `embed_coupling`, and `query_cap`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    filter_response_headers, validate_host_header_bindings, validate_http_request,
};
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_path,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;
use serde_json::json;

fn make_profile(names: &[&str]) -> CapabilityProfile {
    let set: BTreeSet<String> = names.iter().map(|s| (*s).to_owned()).collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set)
}

fn make_query(graph_byte: u8) -> Query {
    let var = Variable::new("s").unwrap_or_else(|_| unreachable!());
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn make_snapshot(graph_byte: u8) -> Snapshot {
    let record = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1; 32]));
    let triple = Triple::new(
        Term::typed(1, vec![10]),
        Term::typed(2, vec![20]),
        Term::typed(3, vec![30]),
    );
    Snapshot::new(vec![StoredAssertion {
        record,
        index: 0,
        graph: LogicalGraphId::new([graph_byte; 32]),
        triple,
        source_record: None,
    }])
}

proptest! {
    #[test]
    fn http_method_parse_and_semantics(
        method_idx in 0_usize..5,
        lower in any::<bool>(),
        bad_method in "[A-Z]{7,12}",
    ) {
        let all = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let m = all[method_idx];
        let spelling = if lower {
            m.as_str().to_ascii_lowercase()
        } else {
            m.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&spelling), Ok(m));
        prop_assert_eq!(m.allows_body(), m != HttpMethod::Get);
        prop_assert_eq!(m.idempotent(), !matches!(m, HttpMethod::Post | HttpMethod::Patch));
        prop_assert!(HttpMethod::parse(&bad_method).is_err());
    }

    #[test]
    fn http_request_header_normalization_and_body_guards(
        safe_idx in 0_usize..SAFE_REQUEST_HEADERS.len(),
        val in "[a-zA-Z0-9._/-]{1,24}",
        body in "[a-z0-9]{1,32}",
    ) {
        let header_name = SAFE_REQUEST_HEADERS[safe_idx];
        let upper = header_name.to_ascii_uppercase();

        // GET with non-empty body is rejected.
        let get_with_body = json!({
            "url": "https://example.com/api",
            "method": "GET",
            "body": body,
        });
        prop_assert!(validate_http_request(&get_with_body).is_err());

        // POST with safe uppercase header normalizes to lowercase.
        let post_ok = json!({
            "url": "https://example.com/api",
            "method": "post",
            "headers": { upper.clone(): val.clone() },
            "body": body,
        });
        let parsed = validate_http_request(&post_ok);
        prop_assert!(parsed.is_ok());
        if let Ok(req) = parsed {
            prop_assert_eq!(req.method, HttpMethod::Post);
            prop_assert_eq!(req.headers, vec![(header_name.to_owned(), val.clone())]);
        }

        // Duplicate headers differing only in case are refused.
        let dup_headers = json!({
            "url": "https://example.com/api",
            "headers": { upper: val.clone(), header_name: val.clone() },
        });
        prop_assert!(validate_http_request(&dup_headers).is_err());

        // Header value containing CR/LF is refused.
        let bad_val = format!("{val}\r\nX-Injected: 1");
        let crlf_req = json!({
            "url": "https://example.com/api",
            "headers": { header_name: bad_val },
        });
        prop_assert!(validate_http_request(&crlf_req).is_err());
    }

    #[test]
    fn http_request_bindings_and_response_header_filtering(
        secret in "[a-z][a-z0-9._-]{1,16}",
        safe_resp_idx in 0_usize..SAFE_RESPONSE_HEADERS.len(),
    ) {
        // Binding a custom header with a valid secret name succeeds and lowercases header.
        let ok_binding = HostHeaderBinding {
            entry: "example.com".to_owned(),
            header: "X-Api-Key".to_owned(),
            secret: secret.clone(),
        };
        let validated = validate_host_header_bindings(&[ok_binding]);
        prop_assert!(validated.is_ok());
        if let Ok(list) = validated {
            prop_assert_eq!(list[0].header.as_str(), "x-api-key");
        }

        // Path-traversal secret names and safe-request headers are rejected.
        for bad_secret in [".", "..", "UPPER", "a/b"] {
            let bad = HostHeaderBinding {
                entry: "example.com".to_owned(),
                header: "x-api-key".to_owned(),
                secret: bad_secret.to_owned(),
            };
            prop_assert!(validate_host_header_bindings(&[bad]).is_err());
        }
        let collides_safe = HostHeaderBinding {
            entry: "example.com".to_owned(),
            header: "accept".to_owned(),
            secret,
        };
        prop_assert!(validate_host_header_bindings(&[collides_safe]).is_err());

        // Response header filter keeps only SAFE_RESPONSE_HEADERS and drops Set-Cookie.
        let safe_resp = SAFE_RESPONSE_HEADERS[safe_resp_idx];
        let filtered: BTreeMap<String, String> = filter_response_headers([
            ("Set-Cookie", b"sid=secret".as_slice()),
            (safe_resp, b"ok-value".as_slice()),
        ]);
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert_eq!(filtered.get(safe_resp).map(String::as_str), Some("ok-value"));
    }

    #[test]
    fn embed_coupling_viewport_vs_data_coupled_and_unannotated_waiver(
        channel_name in "[a-z]{2,8}\\.[a-z]{2,8}",
        dir_idx in 0_u8..3,
        unannotated_cap in "custom\\.unannotated\\.[a-z]{3,8}",
        waive in any::<bool>(),
    ) {
        let host = make_profile(&["layout.self", "kv.get"]);
        let child = make_profile(&["http.fetch"]);
        let none = BTreeSet::new();

        // Empty channels => ViewportOnly, separate disclosure, no exfiltration warnings.
        let vp = evaluate_embed(&host, &child, &[], &none, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected EmbedDisclosure");
        prop_assert!(vp.exfiltration_warnings.is_empty());
        prop_assert!(vp.admitted());

        // Non-empty channel => DataCoupled, union disclosure, exfiltration warning iff carries host data.
        let dir = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        let ch = [EmbedChannel::new(&channel_name, dir)];
        let dc = evaluate_embed(&host, &child, &ch, &none, &PROVIDER_REGISTRY);
        prop_assert_eq!(dc.kind, EmbedKind::DataCoupled);
        prop_assert_eq!(dc.disclosure, EmbedDisclosure::Union { merged: host.upsert(&child) });
        prop_assert_eq!(!dc.exfiltration_warnings.is_empty(), dir.carries_host_data());
        prop_assert!(dc.envelope_level >= PurityLevel::L5FetchImpure);

        // Unannotated provider blocks admission unless explicitly waived.
        let mut child_names = BTreeSet::from(["http.fetch".to_owned(), unannotated_cap.clone()]);
        let child_unann = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        prop_assert!(unannotated_names(&child_unann, &PROVIDER_REGISTRY).contains(&unannotated_cap));
        let waived = if waive {
            BTreeSet::from([unannotated_cap.clone()])
        } else {
            BTreeSet::new()
        };
        let eval_unann = evaluate_embed(&host, &child_unann, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(eval_unann.admitted(), waive);
        if !waive {
            prop_assert!(eval_unann.refusals.iter().any(|r| {
                matches!(r, EmbedRefusal::UnannotatedProviders { names } if names.contains(&unannotated_cap))
            }), "expected EmbedRefusal");
        }
        child_names.clear();
    }

    #[test]
    fn query_cap_and_path_cap_attenuation_and_serve_boundaries(
        graph_byte in 1_u8..200,
        expires_at in 10_u64..10_000,
        new_exp in 0_u64..20_000,
        now in 0_u64..20_000,
    ) {
        let g = LogicalGraphId::new([graph_byte; 32]);
        let snap = make_snapshot(graph_byte);
        let q1 = make_query(graph_byte);
        let q2 = make_query(graph_byte.wrapping_add(1));

        let cap = QueryCap::issue_for_snapshot(g, &q1, &snap, expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        // Single-query cap attenuation monotonicity.
        let att = cap.attenuate(new_exp);
        if new_exp <= expires_at {
            prop_assert!(att.is_ok());
            if let Ok(narrowed) = att {
                prop_assert_eq!(narrowed.expires_at, new_exp);
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
            }
        } else {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_exp,
                })
            );
        }

        // Serve enforces expiry and query digest before returning rows.
        let served = serve(&cap, &q1, &snap, &Profile::INITIAL, now);
        if now >= expires_at {
            prop_assert_eq!(served, Err(ServeError::Expired));
        } else {
            prop_assert!(served.is_ok());
            prop_assert_eq!(
                serve(&cap, &q2, &snap, &Profile::INITIAL, now),
                Err(ServeError::DigestMismatch)
            );
        }

        // Path cap empty issuance is refused; non-empty narrows monotonically.
        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(g, &[], &snap, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );
        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert!(path_cap.names(&q1));
        prop_assert!(!path_cap.names(&q2));
        prop_assert_eq!(path_cap.attenuate(&[], expires_at), Err(PathAttenuateError::EmptySubset));
        prop_assert_eq!(
            path_cap.attenuate(&[q2.digest()], expires_at),
            Err(PathAttenuateError::NotInSet { digest: q2.digest() })
        );
        if now < expires_at {
            prop_assert!(serve_path(&path_cap, &q1, &snap, &Profile::INITIAL, now).is_ok());
            prop_assert_eq!(
                serve_path(&path_cap, &q2, &snap, &Profile::INITIAL, now),
                Err(ServeError::DigestNotInSet)
            );
        }
    }
}
