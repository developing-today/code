//! Cross-module property-based tests for [`id_caps::query_ceiling`] and
//! [`id_caps::http_fetch_url`].
//!
//! Verifies `CeilingQueryCap` freshness admission, monotonic attenuation, and
//! TTL/expiry semantics alongside `http_fetch_url` entry validation, host
//! normalization, and allowlist admission invariants.

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn frontier_at(head_seq: u64) -> Frontier {
    Frontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn host_strategy() -> impl Strategy<Value = String> {
    r"[a-z][a-z0-9]{0,8}\.example\.org"
}

proptest! {
    #[test]
    fn ceiling_query_cap_attenuation_and_ttl_are_monotonic(
        graph_byte in any::<u8>(),
        digest in prop::array::uniform32(any::<u8>()),
        base_seq in 0u64..=10_000u64,
        child_seq in 0u64..=10_000u64,
        base_exp in 100u64..=10_000u64,
        child_exp in 100u64..=10_000u64,
        now in 0u64..=12_000u64,
    ) {
        let cap = CeilingQueryCap {
            graph: LogicalGraphId::new([graph_byte; 32]),
            query_digest: digest,
            ceiling: frontier_at(base_seq),
            expires_at: base_exp,
        };

        prop_assert_eq!(cap.is_expired(now), now >= base_exp);
        prop_assert_eq!(cap.remaining_ttl_secs(now), base_exp.saturating_sub(now));
        prop_assert_eq!(cap.admits(&frontier_at(child_seq)), child_seq <= base_seq);

        let att = cap.attenuate(child_exp, frontier_at(child_seq));
        if child_exp > base_exp {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: base_exp,
                    requested: child_exp,
                })
            );
        } else if child_seq > base_seq {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            prop_assert!(att.is_ok());
            if let Ok(child) = att {
                prop_assert_eq!(child.graph, cap.graph);
                prop_assert_eq!(child.query_digest, cap.query_digest);
                prop_assert!(child.expires_at <= cap.expires_at);
                // Anything admitted by the attenuated cap is also admitted by the parent.
                prop_assert!(cap.admits(&child.ceiling));
            }
        }
    }

    #[test]
    fn http_fetch_url_normalization_validation_and_source_admission(
        host in host_strategy(),
        other_host in host_strategy(),
        secure in any::<bool>(),
        path_seg in "[a-z0-9_-]{1,12}",
        capture_ms in prop::option::of(1u64..=60_000u64),
    ) {
        let upper = host.to_ascii_uppercase();
        let norm = normalize_http_fetch_host(&upper);
        prop_assert_eq!(&norm, &host);
        prop_assert_eq!(normalize_http_fetch_host(&norm), norm);

        let scheme = if secure { "https" } else { "http" };
        let url = format!("{scheme}://{upper}/{path_seg}");
        // Allowlist entries are bare hosts (optional :port), not URLs.
        let entry = host.clone();

        prop_assert!(validate_http_fetch_entry(&entry).is_ok());
        let validated_fetch = validate_http_fetch_url(&url);
        let fetched_host = validated_fetch.ok();
        prop_assert_eq!(fetched_host.as_deref(), Some(host.as_str()));
        prop_assert!(http_fetch_entry_admits(&entry, &url));

        let source = HttpFetchSource {
            entry: entry.clone(),
            capture_lifetime_ms: capture_ms,
        };
        prop_assert!(http_fetch_source_admits(&source, &url));

        if other_host != host {
            let other_url = format!("{scheme}://{other_host}/{path_seg}");
            prop_assert!(!http_fetch_entry_admits(&entry, &other_url));
            prop_assert!(!http_fetch_source_admits(&source, &other_url));
        }

        // Credentials in URL must always be refused.
        let with_creds = format!("{scheme}://user:pass@{host}/{path_seg}");
        prop_assert!(validate_http_fetch_url(&with_creds).is_err());
        prop_assert!(!http_fetch_entry_admits(&entry, &with_creds));
    }
}
