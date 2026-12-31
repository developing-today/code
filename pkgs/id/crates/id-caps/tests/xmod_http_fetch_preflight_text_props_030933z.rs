//! Cross-module property-based tests for `http_fetch_url`, `http_request`,
//! and `preflight_text` invariants (Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, HttpRequestArgs, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    bindings_for, filter_response_headers, http_request_result_value,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event};
use proptest::prelude::*;

fn host_label_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9]{0,10}"
}

fn fqdn_strategy() -> impl Strategy<Value = String> {
    (host_label_strategy(), host_label_strategy()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn safe_secret_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}".prop_filter("not dot components", |s| s != "." && s != "..")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_http_fetch_entry_admission_and_request_contract(
        host in fqdn_strategy(),
        trailing_dot in any::<bool>(),
        port in 1025u16..=65534u16,
        lifetime_ms in proptest::option::of(1u64..=86_400_000u64),
        method_idx in 0usize..5,
        body_text in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let raw_entry = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let canonical_bare = validate_http_fetch_entry(&raw_entry)
            .expect("valid host entry must pass validation");
        let normalized = normalize_http_fetch_host(&host);
        prop_assert_eq!(canonical_bare.as_str(), normalized.as_str());
        prop_assert!(!canonical_bare.ends_with('.'));

        let canonical_with_port = validate_http_fetch_entry(&format!("{raw_entry}:{port}"))
            .expect("valid host:port entry must pass validation");
        let expected_with_port = format!("{canonical_bare}:{port}");
        prop_assert_eq!(canonical_with_port.as_str(), expected_with_port.as_str());

        let https_default_url = format!("https://{host}/v1/items");
        let https_explicit_port_url = format!("https://{host}:{port}/v1/items");
        let cred_url = format!("https://user:secret@{host}/v1/items");
        let ftp_url = format!("ftp://{host}/v1/items");

        let validated_default = validate_http_fetch_url(&https_default_url);
        prop_assert_eq!(
            validated_default.as_deref().ok(),
            Some(canonical_bare.as_str())
        );
        prop_assert!(validate_http_fetch_url(&cred_url).is_err());
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());

        // Bare entry admits default port only; explicit port entry admits that port only.
        let bare_source = HttpFetchSource {
            entry: canonical_bare.clone(),
            capture_lifetime_ms: lifetime_ms,
        };
        let port_source = HttpFetchSource {
            entry: canonical_with_port.clone(),
            capture_lifetime_ms: lifetime_ms,
        };
        prop_assert!(http_fetch_entry_admits(&canonical_bare, &https_default_url));
        prop_assert!(http_fetch_source_admits(&bare_source, &https_default_url));
        prop_assert!(!http_fetch_entry_admits(&canonical_bare, &https_explicit_port_url));
        prop_assert!(!http_fetch_source_admits(&bare_source, &https_explicit_port_url));
        prop_assert!(http_fetch_entry_admits(&canonical_with_port, &https_explicit_port_url));
        prop_assert!(http_fetch_source_admits(&port_source, &https_explicit_port_url));
        prop_assert!(!http_fetch_entry_admits(&canonical_with_port, &https_default_url));
        prop_assert!(!http_fetch_entry_admits(&canonical_bare, &cred_url));
        prop_assert!(!http_fetch_entry_admits(&canonical_bare, &ftp_url));

        // validate_http_request enforces method/body rules and rejects disallowed or duplicate headers.
        let methods = ["GET", "POST", "PUT", "PATCH", "DELETE"];
        let method_name = methods[method_idx];
        let parsed_method = HttpMethod::parse(method_name).expect("known method must parse");

        let mut safe_headers = BTreeMap::new();
        safe_headers.insert("Accept".to_owned(), "application/json".to_owned());
        let args = HttpRequestArgs {
            url: https_default_url.clone(),
            method: Some(method_name.to_ascii_lowercase()),
            headers: safe_headers,
            body: Some(body_text.clone()),
        };
        let json_args = serde_json::to_value(&args).expect("args serialize");
        let validated = validate_http_request(&json_args);
        if parsed_method.allows_body() {
            let req = validated.expect("non-GET request with safe header and bounded body passes");
            prop_assert_eq!(req.host, canonical_bare);
            prop_assert_eq!(req.method, parsed_method);
            prop_assert_eq!(req.headers, vec![("accept".to_owned(), "application/json".to_owned())]);
            prop_assert_eq!(req.body, body_text.into_bytes());
        } else {
            prop_assert_eq!(validated, Err(CapError::bad_args_with("body_not_allowed")));
        }

        // Case-insensitive duplicate safe header must be refused.
        let mut dup_headers = BTreeMap::new();
        dup_headers.insert("Accept".to_owned(), "application/json".to_owned());
        dup_headers.insert("accept".to_owned(), "text/plain".to_owned());
        let dup_json = serde_json::to_value(&HttpRequestArgs {
            url: https_default_url.clone(),
            method: Some("GET".to_owned()),
            headers: dup_headers,
            body: None,
        })
        .expect("dup args serialize");
        prop_assert_eq!(
            validate_http_request(&dup_json),
            Err(CapError::bad_args_with("duplicate_header"))
        );

        // Credential headers set by a program are always refused.
        let mut auth_headers = BTreeMap::new();
        auth_headers.insert("Authorization".to_owned(), "Bearer leaked".to_owned());
        let auth_json = serde_json::to_value(&HttpRequestArgs {
            url: https_default_url,
            method: Some("GET".to_owned()),
            headers: auth_headers,
            body: None,
        })
        .expect("auth args serialize");
        prop_assert_eq!(
            validate_http_request(&auth_json),
            Err(CapError::bad_args_with("header_not_allowed"))
        );
    }

    #[test]
    fn prop_host_header_bindings_and_response_filter_isolation(
        host in fqdn_strategy(),
        other_host in fqdn_strategy(),
        secret in safe_secret_name_strategy(),
        etag_val in "[a-zA-Z0-9._-]{1,32}",
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
    ) {
        let canonical = normalize_http_fetch_host(&host);
        let other_canonical = normalize_http_fetch_host(&other_host);
        prop_assume!(canonical != other_canonical);

        let binding = HostHeaderBinding {
            entry: host.clone(),
            header: "Authorization".to_owned(),
            secret: secret.clone(),
        };
        let checked = validate_host_header_bindings(std::slice::from_ref(&binding))
            .expect("valid host header binding must pass");
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(checked[0].entry.as_str(), canonical.as_str());
        prop_assert_eq!(checked[0].header.as_str(), "authorization");

        // Credentials apply to matching host and never follow redirects to another host.
        let target_url = format!("https://{host}/api");
        let redirect_url = format!("https://{other_host}/api");
        prop_assert_eq!(bindings_for(&checked, &target_url).len(), 1);
        prop_assert!(bindings_for(&checked, &redirect_url).is_empty());

        // Duplicate (entry, header) bindings are refused.
        prop_assert!(validate_host_header_bindings(&[binding.clone(), binding]).is_err());

        // Binding a program-settable safe request header is refused to prevent collision.
        let colliding = HostHeaderBinding {
            entry: host.clone(),
            header: SAFE_REQUEST_HEADERS[safe_idx].to_owned(),
            secret,
        };
        prop_assert!(validate_host_header_bindings(&[colliding]).is_err());

        // Path-traversal secret names are refused.
        for bad_secret in [".", "..", "../escape"] {
            let bad = HostHeaderBinding {
                entry: host.clone(),
                header: "x-api-key".to_owned(),
                secret: bad_secret.to_owned(),
            };
            prop_assert!(validate_host_header_bindings(&[bad]).is_err());
        }

        // Response header filtering drops Set-Cookie and CRLF-injected values, keeping safe headers.
        let raw_headers = [
            ("ETag", etag_val.as_bytes()),
            ("Set-Cookie", b"session=secret" as &[u8]),
            ("Cache-Control", b"no-store\r\nX-Injected: 1" as &[u8]),
            ("X-Custom-Secret", b"top-secret" as &[u8]),
        ];
        let filtered = filter_response_headers(raw_headers);
        prop_assert_eq!(filtered.get("etag").map(String::as_str), Some(etag_val.as_str()));
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key("cache-control"));
        prop_assert!(!filtered.contains_key("x-custom-secret"));
        for key in filtered.keys() {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&key.as_str()));
        }

        // Serialized result event stays strictly within MAX_EVENT_BYTES.
        let val = http_request_result_value("req-1", &target_url, 200, filtered, "aGVsbG8=", 5)
            .expect("small response fits within MAX_EVENT_BYTES");
        let framed = result_event("req-1", Ok(val));
        prop_assert!(framed.len() <= MAX_EVENT_BYTES);
    }

    #[test]
    fn prop_preflight_text_escaping_ordering_and_depth_bounds(
        raw_subject in "[a-zA-Z0-9._\n\r\t\x1b]{1,120}",
        include_blocking in any::<bool>(),
        depth in 1usize..=16,
        uncertified in any::<bool>(),
    ) {
        let mut disagreements = vec![Disagreement {
            subject: raw_subject.clone(),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: Some(Side::Declared),
        }];
        if include_blocking {
            disagreements.push(Disagreement {
                subject: format!("blk.{raw_subject}"),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: Some(Side::Scanned),
            });
        }
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let lines: Vec<&str> = rendered.lines().collect();
        prop_assert!(!lines.is_empty());
        prop_assert!(lines.len() <= 130);
        if report.passes() {
            prop_assert_eq!(lines[0], "Capability compatibility passed.");
        } else {
            prop_assert_eq!(lines[0], "Capability compatibility blocked.");
        }
        // Control characters in subjects cannot break out of bullet lines.
        for line in &lines[1..] {
            prop_assert!(line.starts_with("- "));
            prop_assert!(!line.contains('\r'));
            prop_assert!(!line.contains('\x1b'));
        }
        // Blocking lines must appear before advisory lines.
        if include_blocking {
            let advisory_pos = lines.iter().position(|l| l.starts_with("- Advisory:"));
            let blocking_pos = lines.iter().position(|l| l.starts_with("- Capability \"blk."));
            prop_assert!(blocking_pos.is_some());
            prop_assert!(advisory_pos.is_some());
            prop_assert!(blocking_pos < advisory_pos);
        }

        // Build a nested ShortfallNode chain of `depth` to verify MAX_DEPTH = 12 enforcement.
        let mut tree = ShortfallNode::Atom {
            cap: raw_subject.clone(),
            param: None,
            reason: ShortfallReason::NotOfferedByHost,
            detail: "outside ceiling".to_owned(),
        };
        for _ in 0..depth {
            tree = ShortfallNode::AllOfFailed {
                children: vec![tree],
            };
        }
        let mut exceeded = BTreeSet::new();
        exceeded.insert(raw_subject);
        let refusal = PreflightRefusal {
            world_id: "world-1".to_owned(),
            release_digest: "sha256:test".to_owned(),
            client_platform: "web".to_owned(),
            shortfall: Some(tree),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: exceeded,
            scanned_not_granted: BTreeSet::new(),
        };
        let refusal_text = render_refusal(&refusal);
        let r_lines: Vec<&str> = refusal_text.lines().collect();
        prop_assert_eq!(r_lines[0], "Capability preflight blocked.");
        prop_assert!(r_lines.len() <= 130);
        if depth >= 12 {
            prop_assert!(refusal_text.ends_with("- Additional details omitted.\n"));
        }
    }
}
