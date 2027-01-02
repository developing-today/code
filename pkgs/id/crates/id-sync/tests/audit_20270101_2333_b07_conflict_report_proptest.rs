//! Property-based tests for federation slice `b07_conflict_report`.

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    VERSION_DOMAIN, VersionHeader, conflict_key,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn version_header_encode_decode_canonicalizes_parents(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        body in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));
        let decoded = VersionHeader::decode(&encoded);
        prop_assert!(decoded.is_some());
        if let Some(got) = decoded {
            let expected_parents: Vec<[u8; 32]> = parents
                .into_iter()
                .collect::<BTreeSet<[u8; 32]>>()
                .into_iter()
                .collect();
            prop_assert_eq!(got.object_id, object_id);
            prop_assert_eq!(got.resolves, resolves);
            prop_assert_eq!(got.parents, expected_parents);
            prop_assert_eq!(got.body, body);
        }
    }

    #[test]
    fn version_header_decode_rejects_truncated_buffer(
        object_id in any::<[u8; 32]>(),
        body in proptest::collection::vec(any::<u8>(), 1..64),
        extra_cut in 1usize..64,
    ) {
        // The body is the unframed remainder of the payload (no length
        // field), so truncating only body bytes still decodes, with a
        // shorter body. Cut past the whole body, into the fixed header
        // (domain / object_id / resolves tag / parent count), which
        // decode must reject as truncated.
        let body_len = body.len();
        let header = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body,
        };
        let encoded = header.encode();
        let keep = encoded.len().saturating_sub(body_len + extra_cut);
        let truncated = encoded.get(..keep).unwrap_or_default();
        prop_assert!(VersionHeader::decode(truncated).is_none());
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_invariant(
        versions in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
    ) {
        let k1 = conflict_key(&versions);
        let mut reversed = versions.clone();
        reversed.reverse();
        let k2 = conflict_key(&reversed);
        prop_assert_eq!(k1, k2);

        let mut duped = versions.clone();
        duped.extend(versions);
        let k3 = conflict_key(&duped);
        prop_assert_eq!(k1, k3);
    }
}

#[test]
fn version_domain_matches_v1_prefix() {
    assert_eq!(VERSION_DOMAIN, b"id-sync/b07-version/v1");
}
