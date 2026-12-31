//! Property-based tests for `id_sync::federation::slices::b07_conflict_report` (Refs #10248).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    RetentionPolicy, VERSION_DOMAIN, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::FreshnessWindow;
use proptest::prelude::*;

fn id32(seed: u8) -> [u8; 32] {
    let mut out = [seed; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(29).wrapping_add(3);
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn version_header_encode_decode_canonical_round_trip(
        obj_seed in any::<u8>(),
        resolves_seed in proptest::option::of(any::<u8>()),
        parent_seeds in prop::collection::vec(any::<u8>(), 0..10),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let parents: Vec<[u8; 32]> = parent_seeds.into_iter().map(id32).collect();
        let expected_parents: Vec<[u8; 32]> = parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let header = VersionHeader {
            object_id: id32(obj_seed),
            resolves: resolves_seed.map(id32),
            parents,
            body: body.clone(),
        };

        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.object_id, header.object_id);
        prop_assert_eq!(decoded.resolves, header.resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);

        // Re-encoding decoded canonical header is byte-for-byte idempotent.
        prop_assert_eq!(decoded.encode(), encoded);
    }

    #[test]
    fn version_header_decode_rejects_malformed_inputs(
        obj_seed in any::<u8>(),
        bad_tag in 2u8..=u8::MAX,
        p_a in 1u8..200,
        p_b in 1u8..200,
        body in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let valid = VersionHeader {
            object_id: id32(obj_seed),
            resolves: None,
            parents: vec![id32(p_a)],
            body,
        };
        let encoded = valid.encode();

        // Wrong domain prefix fails closed.
        let mut wrong_domain = encoded.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Any truncation before body starts fails closed.
        let header_prefix_len = VERSION_DOMAIN.len() + 32 + 1 + 4 + 32;
        for cut in [0, VERSION_DOMAIN.len(), VERSION_DOMAIN.len() + 31, header_prefix_len - 1] {
            if cut < encoded.len() {
                prop_assert_eq!(VersionHeader::decode(&encoded[..cut]), None);
            }
        }

        // Invalid resolves tag (>= 2) fails closed.
        let mut bad_tag_buf = encoded.clone();
        bad_tag_buf[VERSION_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&bad_tag_buf), None);

        // Non-strictly-ascending / duplicate parents fail closed.
        let mut dup_parents = VERSION_DOMAIN.to_vec();
        dup_parents.extend_from_slice(&id32(obj_seed));
        dup_parents.push(0);
        dup_parents.extend_from_slice(&2u32.to_be_bytes());
        let lo = id32(p_a.min(p_b));
        let hi = id32(p_a.max(p_b));
        dup_parents.extend_from_slice(&hi);
        dup_parents.extend_from_slice(&lo);
        prop_assert_eq!(VersionHeader::decode(&dup_parents), None);
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_invariant_and_policy_digest_tracks_params(
        seeds in prop::collection::vec(any::<u8>(), 1..8),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..1_000,
        retain_for in 1u64..100_000,
    ) {
        let ids: Vec<[u8; 32]> = seeds.iter().copied().map(id32).collect();
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let k_fwd = conflict_key(&ids);
        let k_rev = conflict_key(&reversed);
        let k_dup = conflict_key(&duplicated);
        prop_assert_eq!(k_fwd, k_rev);
        prop_assert_eq!(k_fwd, k_dup);

        // Policy digest is deterministic and sensitive to freshness and retention.
        let w1 = FreshnessWindow { max_age, max_future_skew };
        let w2 = FreshnessWindow { max_age: max_age + 1, max_future_skew };
        let r1 = RetentionPolicy { retain_for };
        let r2 = RetentionPolicy { retain_for: retain_for + 1 };

        let d1 = policy_digest(&[], w1, r1);
        prop_assert_eq!(d1, policy_digest(&[], w1, r1));
        prop_assert_ne!(d1, policy_digest(&[], w2, r1));
        prop_assert_ne!(d1, policy_digest(&[], w1, r2));
    }
}
