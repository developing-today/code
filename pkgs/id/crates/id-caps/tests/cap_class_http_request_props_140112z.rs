//! Property-based tests for `cap_class` disclosure taxonomy and `http_request`
//! method/header/binding validation invariants (run `140112z`).
//!
//! Refs #4403, #25105.

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HOST_HEADER_BINDINGS, MAX_SECRET_NAME_BYTES,
    SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, filter_response_headers,
    validate_host_header_bindings,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cap_class_lookup_and_resolution_are_consistent_for_any_id(id in ".*") {
        let looked_up = cap_class(&id);
        let resolved = resolve_cap_class(&id);
        let known = is_known_cap_class(&id);

        prop_assert_eq!(looked_up.is_some(), known);
        if let Some(cls) = looked_up {
            prop_assert_eq!(resolved, cls);
            prop_assert_eq!(cls.id, id.as_str());
            prop_assert!(!cls.is_unknown());
            prop_assert_eq!(cls.is_none(), cls.id == CLASS_NONE);
            prop_assert_eq!(cls.disclosing(), cls.message.is_some());
        } else {
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert!(resolved.is_unknown());
            prop_assert!(resolved.disclosing());
        }
    }

    #[test]
    fn http_method_parse_is_case_insensitive_and_roundtrips(
        idx in 0usize..5,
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
        let wire = m.as_str();
        let input = if lowercase {
            wire.to_ascii_lowercase()
        } else {
            wire.to_owned()
        };
        let parsed = HttpMethod::parse(&input);
        prop_assert_eq!(parsed.ok(), Some(m));
        prop_assert_eq!(m.allows_body(), !matches!(m, HttpMethod::Get));
        prop_assert_eq!(
            m.idempotent(),
            matches!(m, HttpMethod::Get | HttpMethod::Put | HttpMethod::Delete)
        );
    }

    #[test]
    fn filter_response_headers_admits_only_safe_allowlist_in_lowercase(
        raw_name in "[a-zA-Z0-9-]{1,24}",
        raw_val in "[a-zA-Z0-9 .;,=:/_-]{0,64}",
    ) {
        let filtered = filter_response_headers([(raw_name.as_str(), raw_val.as_bytes())]);
        let lower = raw_name.to_ascii_lowercase();
        let is_safe = SAFE_RESPONSE_HEADERS.contains(&lower.as_str());
        prop_assert_eq!(filtered.contains_key(&lower), is_safe);
        for k in filtered.keys() {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&k.as_str()));
            prop_assert_eq!(k, &k.to_ascii_lowercase());
        }
    }

    #[test]
    fn host_header_bindings_reject_safe_request_headers_and_path_traversal_secrets(
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        bad_secret in prop_oneof![
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just(String::new()),
            Just("UPPER".to_owned()),
            Just("a/b".to_owned()),
            Just("x".repeat(MAX_SECRET_NAME_BYTES + 1)),
        ],
    ) {
        let safe_hdr = SAFE_REQUEST_HEADERS[safe_idx];
        let safe_collision = HostHeaderBinding {
            entry: "https://api.example.com".to_owned(),
            header: safe_hdr.to_owned(),
            secret: "api_key".to_owned(),
        };
        prop_assert!(validate_host_header_bindings(&[safe_collision]).is_err());

        let bad_sec = HostHeaderBinding {
            entry: "https://api.example.com".to_owned(),
            header: "authorization".to_owned(),
            secret: bad_secret,
        };
        prop_assert!(validate_host_header_bindings(&[bad_sec]).is_err());
    }

    #[test]
    fn host_header_bindings_canonicalize_valid_bindings_and_reject_duplicates(
        secret in "[a-z0-9][a-z0-9._-]{1,24}",
        hdr_suffix in "[a-z0-9]{1,12}",
    ) {
        let header_upper = format!("X-AUTH-{hdr_suffix}").to_ascii_uppercase();
        let binding = HostHeaderBinding {
            entry: "https://api.example.com".to_owned(),
            header: header_upper.clone(),
            secret: secret.clone(),
        };
        let checked = validate_host_header_bindings(&[binding.clone()]);
        prop_assert!(checked.is_ok());
        if let Ok(list) = checked {
            prop_assert_eq!(list.len(), 1);
            prop_assert_eq!(&list[0].header, &header_upper.to_ascii_lowercase());
            prop_assert_eq!(&list[0].secret, &secret);
        }

        // Duplicate (entry, header) must be rejected.
        prop_assert!(validate_host_header_bindings(&[binding.clone(), binding]).is_err());
    }
}

#[test]
fn cap_class_table_has_unique_ids_and_version_is_positive() {
    assert!(CAP_CLASS_TABLE_VERSION >= 1);
    assert_eq!(UNKNOWN_CAP_CLASS.id, CLASS_UNKNOWN);
    assert!(MAX_HOST_HEADER_BINDINGS > 0);
    let mut ids = std::collections::BTreeSet::new();
    for cls in CAP_CLASSES {
        assert!(ids.insert(cls.id), "duplicate cap class id: {}", cls.id);
        assert_eq!(cap_class(cls.id), Some(cls));
    }
}
