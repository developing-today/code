//! Property-based tests for federation slice `b22_loop_inform`.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::OriginQuery;
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    NOTICE_DOMAIN, Notice, NoticeKind, verify_notice,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn signed_duplicate_notice_verifies_and_deduplicates_recipients(
        origin_secret in any::<[u8; 32]>(),
        reporter_secret in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        sender in prop::option::of(any::<[u8; 32]>()),
        observed_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let reporter_key = SigningKey::from_bytes(&reporter_secret);
        let binding = QueryBinding {
            query_digest,
            scope: b"scope-loop".to_vec(),
            issued_at: 10,
            expires_at: 200,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let origin = query.origin;
        let reporter = reporter_key.verifying_key().to_bytes();

        let mut notice = Notice {
            request_id: query.request_id,
            origin,
            reporter,
            sender,
            kind: NoticeKind::DuplicateInFlight,
            observed_at,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        let pre1 = notice.preimage();
        prop_assert!(pre1.starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(pre1, notice.preimage());

        notice.sign(&reporter_key);
        prop_assert!(verify_notice(&query, &notice).is_ok());

        let recips = notice.recipients();
        prop_assert!(recips.contains(&origin));
        match sender {
            Some(s) if s != origin => {
                prop_assert_eq!(recips.len(), 2);
                prop_assert!(recips.contains(&s));
            }
            _ => {
                prop_assert_eq!(recips.len(), 1);
            }
        }
    }
}

#[test]
fn notice_domain_and_kind_flags_are_stable() {
    assert_eq!(NOTICE_DOMAIN, b"id-sync/b22-notice/v1");
    assert!(!NoticeKind::DuplicateInFlight.is_loop());
    assert!(!NoticeKind::DuplicateCompleted { outcome: [0u8; 32] }.is_loop());
    assert!(NoticeKind::Loop.is_loop());
    assert_eq!(
        NoticeKind::DuplicateInFlight.as_str(),
        "duplicate_in_flight"
    );
    assert_eq!(
        NoticeKind::DuplicateCompleted { outcome: [0u8; 32] }.as_str(),
        "duplicate_completed"
    );
}
