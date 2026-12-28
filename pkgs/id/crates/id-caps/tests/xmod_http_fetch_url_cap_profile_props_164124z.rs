//! Cross-module property-based tests for `http_fetch_url` and `cap_profile`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T16:41:24Z
//! - Run timestamp (America/Chicago): 2026-12-27T10:41:24-06:00
//! - Randomization seed: Gemini|2026-12-27T16:41:24Z|2026-12-27T10:41:24-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::http_fetch_url::{
    MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn http_fetch_url_normalization_entry_admittance_and_scheme_refusal(
        host_label in "[a-z][a-z0-9]{1,10}",
        path_seg in "[a-z0-9]{1,10}",
    ) {
        let host = format!("{host_label}.example.com");
        let upper_host = host.to_uppercase();
        prop_assert_eq!(normalize_http_fetch_host(&upper_host), host.as_str());

        // Entries are host-form (optional :port), never URLs (http_fetch_url.rs #18746).
        let entry = host.clone();
        let normalized_entry = validate_http_fetch_entry(&entry).unwrap();
        let url = format!("https://{host}/api/{path_seg}");
        prop_assert!(validate_http_fetch_url(&url).is_ok());
        prop_assert!(http_fetch_entry_admits(&normalized_entry, &url));
        prop_assert!(!http_fetch_entry_admits(&normalized_entry, "https://other.example.com/api/x"));
        let http_url = format!("http://{host}/api/{path_seg}");
        // Admission is host+port only; scheme refusal lives in validate_http_fetch_url.
        prop_assert!(http_fetch_entry_admits(&normalized_entry, &http_url));
        let ftp_url = format!("ftp://{host}/api/{path_seg}");
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());
        prop_assert!(MAX_HTTP_FETCH_SOURCES >= 16);
    }

    #[test]
    fn cap_profile_roundtrip_subset_and_http_fetch_allowlist_integration(
        host_label in "[a-z][a-z0-9]{1,8}",
        include_optional_tick in any::<bool>(),
        bogus_suffix in "[a-z]{3,8}",
    ) {
        let host = format!("{host_label}.example.com");
        let entry = validate_http_fetch_entry(&host).unwrap();

        let optional = if include_optional_tick {
            vec![OptionalClause {
                id: "tick".to_owned(),
                expr: CapExpr::atom("time.tick"),
                degrade_note: Some("manual refresh".to_owned()),
            }]
        } else {
            Vec::new()
        };

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom("time.now"),
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([("allow".to_owned(), ParamVal::StrList(vec![entry.clone()]))]),
                ),
            ]),
            optional,
        };

        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        let roundtripped = profile.to_doc();
        let reparsed = TypedCapProfile::from_doc(&roundtripped).unwrap();
        prop_assert_eq!(&profile, &reparsed);
        prop_assert_eq!(profile.has_optional(), include_optional_tick);
        prop_assert!(profile.contains(CapName::parse("http.fetch").unwrap()));
        prop_assert!(profile.contains(CapName::parse("time.now").unwrap()));
        prop_assert!(profile.is_subset_of(&profile));
        prop_assert!(profile.names_not_in(&profile).is_empty());

        // Unknown capability names always fail closed.
        let bogus = format!("unknown.{bogus_suffix}");
        prop_assert_eq!(
            CapName::parse(&bogus),
            Err(CapProfileError::UnknownCapability { name: bogus })
        );

        // Verified http.fetch entry admits matching URLs under the validated profile.
        let v1_url = format!("https://{host}/v1/items");
        prop_assert!(http_fetch_entry_admits(&entry, &v1_url));
    }
}
