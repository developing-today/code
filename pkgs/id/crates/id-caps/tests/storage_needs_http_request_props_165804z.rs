//! Property-based tests for `id_caps::storage_needs` and `id_caps::http_request`.
//!
//! Producer run: 2026-12-30T16:58:04Z (2026-12-30T10:58:04-06:00)
//! Seed: Gemini|2026-12-30T16:58:04Z|2026-12-30T10:58:04-06:00
//! Refs #4403, Refs #25105

use std::collections::BTreeMap;

use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    bindings_for, filter_response_headers, http_request_result_value,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, StorageNeedsError,
    storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn valid_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}"
}

proptest! {
    #[test]
    fn need_kind_and_journal_ordering_roundtrip(k_idx in 0usize..4usize, o_idx in 0usize..2usize) {
        let kind = NeedKind::ALL[k_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(kind.is_durable(), !matches!(kind, NeedKind::EphemeralSessionScratch));

        let ordering = JournalOrdering::ALL[o_idx];
        prop_assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
    }

    #[test]
    fn storage_needs_ephemeral_and_blob_quota_bounds(
        name in valid_need_name(),
        max_total in 1u64..1_000_000u64,
        excess in 1u64..10_000u64,
        required in any::<bool>(),
    ) {
        let scratch_toml = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_total}\nrequired = {required}\n"
        );
        let parsed = storage_needs_from_app_toml(&scratch_toml);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            prop_assert!(!needs.is_empty());
            prop_assert!(needs.is_ephemeral_only());
            let req_names: Vec<&str> = needs.required().collect();
            if required {
                prop_assert_eq!(req_names, vec![name.as_str()]);
            } else {
                prop_assert!(req_names.is_empty());
            }
        }

        // BlobQuota rejects max_object_bytes > max_total_bytes.
        let bad_obj = max_total.saturating_add(excess);
        let bad_blob_toml = format!(
            "[storage.needs.{name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {max_total}\nmax_object_bytes = {bad_obj}\naccess = \"private_world\"\nrange_read = false\n"
        );
        let blob_res = storage_needs_from_app_toml(&bad_blob_toml);
        prop_assert!(blob_res.is_err());
    }

    #[test]
    fn storage_needs_rejects_location_fields_and_oversized_names(
        name in valid_need_name(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
    ) {
        let forbidden = LOCATION_FIELDS[loc_idx];
        let toml_src = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n{forbidden} = \"bad\"\n"
        );
        let res = storage_needs_from_app_toml(&toml_src);
        prop_assert_eq!(
            res,
            Err(StorageNeedsError::LocationField {
                need: name,
                field: forbidden.to_owned(),
            })
        );

        let too_long = "a".repeat(MAX_NEED_NAME_BYTES + 1);
        let long_toml = format!(
            "[storage.needs.{too_long}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&long_toml),
            Err(StorageNeedsError::InvalidName(too_long))
        );
    }

    #[test]
    fn http_method_case_insensitive_parse_and_semantics(
        idx in 0usize..5usize,
        lowercase in any::<bool>(),
    ) {
        let methods = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let m = methods[idx];
        let raw = if lowercase {
            m.as_str().to_ascii_lowercase()
        } else {
            m.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&raw).ok(), Some(m));
        prop_assert_eq!(m.allows_body(), !matches!(m, HttpMethod::Get));
        prop_assert_eq!(m.idempotent(), !matches!(m, HttpMethod::Post | HttpMethod::Patch));
    }

    #[test]
    fn validate_http_request_enforces_get_body_and_safe_headers(
        host in "[a-z]{3,12}\\.example\\.com",
        hdr_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        val in "[a-zA-Z0-9._/-]{1,32}",
    ) {
        let safe_hdr = SAFE_REQUEST_HEADERS[hdr_idx];
        let ok_args = serde_json::json!({
            "url": format!("https://{host}/api"),
            "method": "post",
            "headers": { safe_hdr.to_ascii_uppercase(): val.clone() },
            "body": "hello"
        });
        let validated = validate_http_request(&ok_args);
        prop_assert!(validated.is_ok());
        if let Ok(req) = validated {
            prop_assert_eq!(req.method, HttpMethod::Post);
            prop_assert_eq!(req.host, host.clone());
            prop_assert_eq!(req.headers, vec![(safe_hdr.to_owned(), val)]);
            prop_assert_eq!(req.body, b"hello".to_vec());
        }

        // GET with non-empty body must be rejected.
        let bad_get = serde_json::json!({
            "url": format!("https://{host}/api"),
            "method": "GET",
            "body": "disallowed"
        });
        prop_assert!(validate_http_request(&bad_get).is_err());

        // Unsafe header (authorization) must be rejected.
        let bad_hdr = serde_json::json!({
            "url": format!("https://{host}/api"),
            "headers": { "authorization": "Bearer secret" }
        });
        prop_assert!(validate_http_request(&bad_hdr).is_err());

        // Oversized body must be rejected.
        let big_body = "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        let bad_body = serde_json::json!({
            "url": format!("https://{host}/api"),
            "method": "POST",
            "body": big_body
        });
        prop_assert!(validate_http_request(&bad_body).is_err());
        prop_assert!(MAX_HTTP_REQUEST_HEADERS > 0);
    }

    #[test]
    fn host_header_bindings_and_filter_response_headers_invariants(
        host in "[a-z]{3,12}\\.example\\.com",
        secret in "[a-z][a-z0-9_]{1,20}",
        resp_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
    ) {
        let bindings = vec![HostHeaderBinding {
            entry: host.clone(),
            header: String::from("authorization"),
            secret: secret.clone(),
        }];
        let validated = validate_host_header_bindings(&bindings);
        prop_assert!(validated.is_ok());
        if let Ok(valid_bindings) = validated {
            let matched = bindings_for(&valid_bindings, &format!("https://{host}/v1"));
            prop_assert_eq!(matched.len(), 1);
            let unmatched = bindings_for(&valid_bindings, "https://other.invalid/v1");
            prop_assert!(unmatched.is_empty());
        }

        // Oversized secret name rejected.
        let bad_bindings = vec![HostHeaderBinding {
            entry: host.clone(),
            header: String::from("authorization"),
            secret: "s".repeat(MAX_SECRET_NAME_BYTES + 1),
        }];
        prop_assert!(validate_host_header_bindings(&bad_bindings).is_err());

        // Response header filtering keeps safe headers and drops unsafe ones.
        let safe_name = SAFE_RESPONSE_HEADERS[resp_idx];
        let raw_headers = vec![
            (safe_name, b"v1".as_slice()),
            ("set-cookie", b"sid=123".as_slice()),
            (safe_name, b"v2".as_slice()),
        ];
        let filtered = filter_response_headers(raw_headers);
        prop_assert!(filtered.len() <= MAX_HTTP_RESPONSE_HEADERS);
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert_eq!(filtered.get(safe_name).map(String::as_str), Some("v1, v2"));

        // Small result value fits within MAX_EVENT_BYTES.
        let res_val = http_request_result_value("req-1", &format!("https://{host}/v1"), 200, BTreeMap::new(), "aGVsbG8=", 5);
        prop_assert!(res_val.is_ok());
    }
}
