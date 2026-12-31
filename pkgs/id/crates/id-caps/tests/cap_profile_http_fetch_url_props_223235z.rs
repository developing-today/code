//! Property-based tests for `cap_profile` and `http_fetch_url` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T22:32:35Z / 2026-12-27T16:32:35-06:00
//! - Seed: Gemini|2026-12-27T22:32:35Z|2026-12-27T16:32:35-06:00
//! - Refs #4403, Refs #25105

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use proptest::prelude::*;

fn known_cap_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("http.fetch"),
        Just("chat.say"),
        Just("chat.history"),
        Just("kv.get"),
        Just("kv.set"),
        Just("layout.self"),
    ]
}

fn host_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}"
}

proptest! {
    #[test]
    fn cap_name_and_typed_profile_round_trip_and_subset_laws(
        a in known_cap_strategy(),
        b in known_cap_strategy(),
        unknown_suffix in "[a-z0-9]{2,10}",
    ) {
        let cap_a = CapName::parse(a)
            .map_err(|e| TestCaseError::fail(format!("CapName::parse({a}) failed: {e}")))?;
        let cap_b = CapName::parse(b)
            .map_err(|e| TestCaseError::fail(format!("CapName::parse({b}) failed: {e}")))?;
        prop_assert_eq!(cap_a.as_str(), a);
        prop_assert_eq!(cap_b.as_str(), b);

        let fake = format!("nonexistent.cap.{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&fake),
            Err(CapProfileError::UnknownCapability { name: fake })
        );

        let doc_a = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(a.to_owned()),
            optional: Vec::new(),
        };
        let doc_ab = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom(a.to_owned()),
                CapExpr::atom(b.to_owned()),
            ]),
            optional: Vec::new(),
        };
        let prof_a = TypedCapProfile::from_doc(&doc_a)
            .map_err(|e| TestCaseError::fail(format!("from_doc a failed: {e}")))?;
        let prof_ab = TypedCapProfile::from_doc(&doc_ab)
            .map_err(|e| TestCaseError::fail(format!("from_doc ab failed: {e}")))?;

        prop_assert!(prof_a.contains(cap_a));
        prop_assert!(prof_a.is_subset_of(&prof_ab));
        prop_assert!(prof_a.names_not_in(&prof_ab).is_empty());

        let rt = TypedCapProfile::from_doc(&prof_ab.to_doc())
            .map_err(|e| TestCaseError::fail(format!("round-trip from_doc failed: {e}")))?;
        prop_assert_eq!(rt, prof_ab);
    }

    #[test]
    fn http_fetch_host_normalization_and_entry_validation(
        sub in host_label_strategy(),
        tld in prop_oneof![Just("com"), Just("org"), Just("net"), Just("dev")],
        port in 1u16..=65535u16,
        path_seg in "[a-z0-9_-]{1,12}",
    ) {
        let host_lower = format!("{sub}.example.{tld}");
        let host_upper = host_lower.to_ascii_uppercase();
        let norm1 = normalize_http_fetch_host(&host_upper);
        let norm2 = normalize_http_fetch_host(&norm1);
        prop_assert_eq!(&norm1, &host_lower);
        prop_assert_eq!(&norm1, &norm2);

        let valid_entry = validate_http_fetch_entry(&host_upper)
            .map_err(|e| TestCaseError::fail(format!("entry validation failed: {e}")))?;
        prop_assert_eq!(&valid_entry, &host_lower);

        let entry_with_port = format!("{host_lower}:{port}");
        let valid_port_entry = validate_http_fetch_entry(&entry_with_port)
            .map_err(|e| TestCaseError::fail(format!("port entry validation failed: {e}")))?;
        prop_assert_eq!(&valid_port_entry, &entry_with_port);

        let scheme_entry = format!("https://{host_lower}");
        prop_assert!(validate_http_fetch_entry(&scheme_entry).is_err());
        let path_entry = format!("{host_lower}/{path_seg}");
        prop_assert!(validate_http_fetch_entry(&path_entry).is_err());
        let user_entry = format!("user@{host_lower}");
        prop_assert!(validate_http_fetch_entry(&user_entry).is_err());
        let wildcard_entry = format!("*.{host_lower}");
        prop_assert!(validate_http_fetch_entry(&wildcard_entry).is_err());

        let url = format!("https://{host_lower}/{path_seg}");
        prop_assert!(validate_http_fetch_url(&url).is_ok());
        prop_assert!(http_fetch_entry_admits(&valid_entry, &url));
    }

    #[test]
    fn http_fetch_source_serde_and_cap_profile_composition(
        sub in host_label_strategy(),
        lifetime in proptest::option::of(1u64..=3_600_000u64),
        path_seg in "[a-z0-9]{1,10}",
    ) {
        let host = format!("{sub}.api.example");
        let src = HttpFetchSource {
            entry: host.clone(),
            capture_lifetime_ms: lifetime,
        };
        let encoded = serde_json::to_string(&src)
            .map_err(|e| TestCaseError::fail(format!("serialize HttpFetchSource failed: {e}")))?;
        let decoded: HttpFetchSource = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize HttpFetchSource failed: {e}")))?;
        prop_assert_eq!(decoded, src.clone());

        let toml_doc = "schema_version = 1\nrequired = { cap = \"http.fetch\" }\n";
        let prof = TypedCapProfile::parse_toml(toml_doc)
            .map_err(|e| TestCaseError::fail(format!("parse_toml failed: {e}")))?;
        let fetch_cap = CapName::parse("http.fetch")
            .map_err(|e| TestCaseError::fail(format!("CapName::parse failed: {e}")))?;
        prop_assert!(prof.contains(fetch_cap));

        let good_url = format!("https://{host}/{path_seg}");
        let other_url = format!("https://other-{host}/{path_seg}");
        prop_assert!(http_fetch_source_admits(&src, &good_url));
        prop_assert!(!http_fetch_source_admits(&src, &other_url));
    }
}
