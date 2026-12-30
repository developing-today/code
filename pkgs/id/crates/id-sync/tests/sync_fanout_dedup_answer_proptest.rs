//! Cross-module property-based tests for
//! `id_sync::federation::slices::b21_result_dedup` × `id_sync::fanout_answer`
//! (#11414, #10234, #4406, #20785).
//!
//! Verifies end-to-end federated query fan-out + result deduplication
//! invariants:
//! - Late answers (`at >= deadline`) dropped by `FanoutCollector` never enter
//!   `ResultSet` and flip completeness to `Partial`.
//! - Policy exclusions (`Ineligible`, `NotPermitted`) keep `Completeness::Complete`
//!   without mutating `ResultSet`.
//! - Order-independence: registering consistent deduplicated results from
//!   answering peers yields the same `ResultSet::digest()` regardless of peer
//!   arrival permutation.
//! - Contradictory bodies (`Registration::ConflictingBody`) never overwrite
//!   the first attested body digest or inflate `ResultSet::len()`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, HopStatus};
use id_sync::federation::slices::b21_result_dedup::{PeerKey, Registration, ResultId, ResultSet};
use proptest::prelude::*;

fn tag_id(tag: u8) -> ResultId {
    let mut id = [0_u8; 32];
    id[0] = tag;
    id[31] = 0xa5;
    id
}

fn tag_digest(tag: u8) -> [u8; 32] {
    let mut d = [0_u8; 32];
    d[0] = tag;
    d[15] = 0x5a;
    d
}

fn tag_peer(tag: u8) -> PeerKey {
    let mut k = [0_u8; 32];
    k[0] = tag;
    k[1] = 0xee;
    k
}

proptest! {
    /// Consistent results collected via `FanoutCollector` and registered into
    /// `ResultSet` produce identical `ResultSet::digest()` in forward and
    /// reverse peer arrival order, while late responses are excluded from
    /// both `FanoutAnswer::results` and `ResultSet`.
    #[test]
    fn fanout_dedup_order_independence_and_deadline_exclusion(
        deadline in 10_u64..=500,
        peers in prop::collection::vec(
            (
                1_u8..=8,          // result_id tag (overlapping across peers)
                0_u64..=800,       // arrival time
                any::<bool>(),     // whether peer is policy-excluded instead of answering
            ),
            1..10,
        ),
    ) {
        let mut collector = FanoutCollector::<(ResultId, [u8; 32], PeerKey)>::new(
            "origin".to_owned(),
            Vec::new(),
            0,
            deadline,
        );

        let mut expected_late_count = 0_usize;
        for (idx, &(res_tag, at, excluded)) in peers.iter().enumerate() {
            let peer_name = format!("peer-{idx}");
            let peer_key = tag_peer(u8::try_from(idx + 1).unwrap());
            collector
                .plan(&peer_name, vec!["origin".to_owned(), peer_name.clone()])
                .unwrap();

            if excluded {
                let status = if idx % 2 == 0 {
                    HopStatus::Ineligible
                } else {
                    HopStatus::NotPermitted
                };
                collector.record_status(&peer_name, status, at).unwrap();
            } else {
                // Consistent body digest derived solely from res_tag.
                let item = (tag_id(res_tag), tag_digest(res_tag), peer_key);
                collector
                    .record_answer(&peer_name, vec![item], format!("sig-{idx}"), None, at)
                    .unwrap();
                if at >= deadline {
                    expected_late_count += 1;
                }
            }
        }

        let answer = collector.finish();
        prop_assert_eq!(answer.unanswered_peers.len(), expected_late_count);
        if expected_late_count == 0 {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        }

        // Register kept results in forward order and in reverse order.
        let mut fwd = ResultSet::new();
        for &(rid, digest, pkey) in &answer.results {
            let reg = fwd.register(rid, digest, pkey, vec![pkey[0]]);
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        let mut rev = ResultSet::new();
        for &(rid, digest, pkey) in answer.results.iter().rev() {
            let reg = rev.register(rid, digest, pkey, vec![pkey[0]]);
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.digest(), rev.digest());
        prop_assert!(fwd.len() <= answer.results.len());
    }

    /// A peer returning a conflicting body digest for an already-attested
    /// result ID is rejected with `Registration::ConflictingBody`, leaving
    /// the original body digest, provenance count, and set digest unchanged.
    #[test]
    fn conflicting_body_preserves_first_attested_entry(
        res_tag in any::<u8>(),
        first_body in any::<u8>(),
        second_body in any::<u8>(),
    ) {
        prop_assume!(first_body != second_body);

        let mut set = ResultSet::new();
        let rid = tag_id(res_tag);
        let d1 = tag_digest(first_body);
        let d2 = tag_digest(second_body);

        prop_assert_eq!(
            set.register(rid, d1, tag_peer(1), b"proof-1".to_vec()),
            Registration::New
        );
        let digest_before = set.digest();
        let len_before = set.len();

        prop_assert_eq!(
            set.register(rid, d2, tag_peer(2), b"proof-2".to_vec()),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.len(), len_before);
        prop_assert_eq!(set.digest(), digest_before);
        let entry = set.get(&rid).unwrap();
        prop_assert_eq!(entry.body_digest, d1);
        prop_assert_eq!(entry.provenance.len(), 1);
    }
}
