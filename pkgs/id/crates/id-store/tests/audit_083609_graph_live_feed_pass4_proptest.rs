#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_store::graph_live_feed` (`GraphIndexLiveAdapter`,
//! `LiveFeedError`, session lifecycle, and wire-refusal invariants).
//!
//! Pass 4 audit (`083609`).

use id_core::graph::live_query::SubQuerySpec;
use id_core::graph::live_sub::{HostConfig, SubError, SubId, VisKey};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal};
use id_store::graph_index::GraphIndex;
use id_core::graph::live_sub::{SubId, VisKey};
use id_store::graph_live_feed::{
    AuthorizedSubscription, CommitDispatch, GraphIndexLiveAdapter, LiveFeedError,
    LiveSubAuthorizer, SessionHandle,
};
use proptest::prelude::*;

struct DenyAllAuthorizer;

impl LiveSubAuthorizer for DenyAllAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, _cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        None
    }
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn graph_live_adapter_is_send_sync_and_default_dispatch_is_empty() {
    assert_send_sync::<GraphIndexLiveAdapter>();
    let dispatch = CommitDispatch::default();
    assert!(dispatch.outcomes.is_empty());
    assert!(dispatch.frames.is_empty());
    assert!(!format!("{dispatch:?}").is_empty());
}

proptest! {
    #[test]
    fn prop_session_open_close_monotonic_and_idempotent(
        store_epoch in any::<u64>(),
        retention in 1usize..64,
        ring_cap in 1usize..32,
        count in 1usize..32,
    ) {
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch,
            retention,
            ring_cap,
        });
        prop_assert_eq!(adapter.driver().feed_count(), 0);
        { let adapter_debug = format!("{adapter:?}"); prop_assert!(!adapter_debug.is_empty()); }

        let mut handles = Vec::with_capacity(count);
        for expected in 1..=count {
            let sid = adapter.open_session();
            prop_assert_eq!(sid, expected as SessionHandle);
            handles.push(sid);
        }

        // Closing an unknown session handle returns false.
        let unknown = (count as SessionHandle).saturating_add(10);
        prop_assert!(!adapter.close_session(unknown));
        prop_assert!(!adapter.close_session(0));

        // Each opened session closes cleanly once and rejects repeated close.
        for sid in handles {
            prop_assert!(adapter.close_session(sid));
            prop_assert!(!adapter.close_session(sid));
        }
    }

    #[test]
    fn prop_unknown_session_rejected_for_client_bytes(
        unknown_sid in any::<SessionHandle>(),
        payload in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let auth = DenyAllAuthorizer;

        let err = adapter
            .handle_client_bytes(unknown_sid, &index, &auth, &payload)
            .unwrap_err();
        prop_assert_eq!(err.class(), "unknown_session");
        prop_assert!(err.to_string().contains(&unknown_sid.to_string()));
    }

    #[test]
    fn prop_malformed_client_bytes_refused_without_panic(
        payload in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(ClientFrame::decode(&payload).is_err());

        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sid = adapter.open_session();
        let auth = DenyAllAuthorizer;

        let frames = adapter
            .handle_client_bytes(sid, &index, &auth, &payload)
            .unwrap();
        prop_assert_eq!(
            frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }]
        );
    }

    #[test]
    fn prop_revoke_unknown_sub_and_vis_key_are_noops(
        raw_sub in any::<u64>(),
        raw_vis in any::<[u8; 32]>(),
    ) {
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sub_id = SubId(raw_sub);
        let vis_key = VisKey(raw_vis);

        prop_assert!(adapter.revoke_sub(sub_id).is_none());
        prop_assert!(adapter.revoke_vis_key(&vis_key).is_empty());
        prop_assert_eq!(adapter.driver().feed_count(), 0);
        let _wm = adapter.head(&vis_key);
    }

    #[test]
    fn prop_live_feed_error_classes_and_display_are_stable(
        sid in any::<SessionHandle>(),
        sub_raw in any::<u64>(),
        seq in any::<u64>(),
        head in any::<u64>(),
    ) {
        let cases = vec![
            (LiveFeedError::InvalidTermEncoding, "invalid_term_encoding"),
            (LiveFeedError::UnknownSession(sid), "unknown_session"),
            (LiveFeedError::StaleMask, "stale_mask"),
            (LiveFeedError::from(SubError::UnknownSub(SubId(sub_raw))), "unknown_sub"),
            (LiveFeedError::from(SubError::CursorMismatch(seq)), "cursor_mismatch"),
            (
                LiveFeedError::from(SubError::CursorAhead { cursor: seq, head }),
                "cursor_ahead",
            ),
            (LiveFeedError::from(SubError::EmptyPage), "empty_page"),
        ];
        for (err, expected_class) in cases {
            prop_assert_eq!(err.class(), expected_class);
            prop_assert!(!err.to_string().is_empty());
            { let err_debug = format!("{err:?}"); prop_assert!(!err_debug.is_empty()); }
        }
    }
}
