//! Property-based tests for `id_caps::abuse_terms` and `id_caps::query_cap`.
//!
//! Producer run: 2026-12-30T19:53:24Z (2026-12-30T13:53:24-06:00)
//! Seed: Gemini|2026-12-30T19:53:24Z|2026-12-30T13:53:24-06:00
//! Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap,
};
use id_core::graph::query::Snapshot;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

proptest! {
    #[test]
    fn abuse_terms_validation_and_bucket_limits_invariants(
        burst in 0u32..15_000u32,
        window_secs in 0u32..5_000u32,
    ) {
        let default_terms = AbuseTerms::default();
        prop_assert!(default_terms.validate().is_ok());
        prop_assert_eq!(default_terms.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(default_terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);

        let rt = RateTerms::new(burst, window_secs);
        let valid = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;
        prop_assert_eq!(rt.validate().is_ok(), valid);

        let terms = AbuseTerms { chat: rt };
        prop_assert_eq!(terms.validate().is_ok(), valid);

        let limits = rt.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(
            limits.frames_per_sec,
            u64::from(burst) / u64::from(window_secs.max(1))
        );
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    #[test]
    fn query_cap_and_path_cap_attenuation_invariants(
        graph_byte in any::<u8>(),
        d1 in any::<u8>(),
        d2 in any::<u8>(),
        d3 in any::<u8>(),
        expires_at in 0u64..100_000u64,
        new_expiry in 0u64..100_000u64,
        now in 0u64..100_000u64,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let frontier_pin = Snapshot::new(Vec::new()).graph_frontier(&graph);

        // Empty path set is refused at issuance.
        prop_assert_eq!(
            QueryPathCap::issue(graph, &[], frontier_pin, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        let cap = QueryCap {
            graph,
            query_digest: [d1; 32],
            frontier_pin,
            expires_at,
        };
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.id(), cap.id());

        // QueryCap::attenuate narrows expiry only.
        let atten = cap.attenuate(new_expiry);
        if new_expiry > expires_at {
            prop_assert_eq!(
                atten,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_expiry,
                })
            );
        } else {
            prop_assert!(atten.is_ok());
            if let Ok(narrowed) = atten {
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrowed.expires_at, new_expiry);
            }
        }

        // QueryPathCap::from_cap lifts a single QueryCap cleanly.
        let single_path = QueryPathCap::from_cap(&cap);
        prop_assert_eq!(single_path.query_digests.len(), 1);
        prop_assert!(single_path.query_digests.contains(&[d1; 32]));
        prop_assert_eq!(single_path.is_expired(now), cap.is_expired(now));

        // Multi-digest path cap attenuation laws.
        let path_cap = QueryPathCap {
            graph,
            query_digests: BTreeSet::from([[d1; 32], [d2; 32]]),
            frontier_pin,
            expires_at,
        };
        prop_assert_eq!(
            path_cap.attenuate(&[], expires_at),
            Err(PathAttenuateError::EmptySubset)
        );

        if d3 != d1 && d3 != d2 {
            prop_assert_eq!(
                path_cap.attenuate(&[[d3; 32]], expires_at),
                Err(PathAttenuateError::NotInSet { digest: [d3; 32] })
            );
        }

        let keep_res = path_cap.attenuate(&[[d1; 32]], new_expiry);
        if new_expiry > expires_at {
            prop_assert_eq!(
                keep_res,
                Err(PathAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_expiry,
                })
            );
        } else {
            prop_assert!(keep_res.is_ok());
            if let Ok(narrowed) = keep_res {
                prop_assert_eq!(narrowed.query_digests, BTreeSet::from([[d1; 32]]));
                prop_assert_eq!(narrowed.expires_at, new_expiry);
            }
        }
    }
}
