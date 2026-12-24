//! Property-based tests for `id_caps::owner_review` key formatting,
//! `ReviewQueue` empty/unknown invariants, `WorldReview` rendering,
//! and `RoleEdit` serialization/rendering contracts.

use id_caps::owner_review::{
    ReviewError, ReviewQueue, RoleEdit, WorldReview, refusal_digests, reviewed_roles, short_key,
};
use proptest::prelude::*;

fn arb_role_edit() -> impl Strategy<Value = RoleEdit> {
    let ident = "[a-z][a-z0-9_\\-]{1,12}";
    prop_oneof![
        (ident, ident).prop_map(|(role, tool)| RoleEdit::AddTool { role, tool }),
        (ident, ident).prop_map(|(role, world)| RoleEdit::AddWorld { role, world }),
        (ident, ident).prop_map(|(role, class)| RoleEdit::AddObjectClass { role, class }),
        (ident, ident).prop_map(|(role, program)| RoleEdit::AddProgram { role, program }),
        (ident, ident).prop_map(|(role, axis)| RoleEdit::RaiseBudget { role, axis }),
        (ident, ident, 1u64..=10_000u64, 1u64..=86_400u64).prop_map(
            |(role, tool, limit, window_secs)| RoleEdit::RaiseRateLimit {
                role,
                tool,
                limit,
                window_secs,
            }
        ),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_short_key_is_deterministic_lowercase_hex(
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let s1 = short_key(&key);
        let s2 = short_key(&key);
        prop_assert_eq!(&s1, &s2);
        prop_assert!(!s1.is_empty());
        prop_assert!(s1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }

    #[test]
    fn prop_review_queue_handles_arbitrary_ttls_and_unknown_ids(
        ttl_secs in 0u64..=1_000_000u64,
        req_id in any::<u64>(),
        now in any::<u64>(),
        approver in "[a-z]{2,12}",
    ) {
        let mut queue = ReviewQueue::new(ttl_secs);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.request(req_id).is_none());
        prop_assert!(queue.expire(now).is_empty());
        prop_assert_eq!(
            queue.deny(req_id, &approver, now),
            Err(ReviewError::NotPending { request_id: req_id })
        );
        prop_assert!(queue.resolutions().is_empty());
    }

    #[test]
    fn prop_empty_world_review_preserves_name_and_renders(
        world in "[a-z][a-z0-9\\-]{1,16}",
        recent_limit in 0usize..=64usize,
        probe_key in prop::array::uniform32(any::<u8>()),
    ) {
        let review = WorldReview::from_audit(&world, std::iter::empty(), recent_limit);
        prop_assert_eq!(review.world.as_str(), world.as_str());
        prop_assert!(review.agents.is_empty());
        prop_assert!(review.agent(&probe_key).is_none());
        prop_assert!(reviewed_roles(&review).is_empty());
        let rendered = review.render();
        prop_assert!(!rendered.is_empty());
        prop_assert!(rendered.contains(&world));

        let digests = refusal_digests(std::iter::empty(), |_| 1);
        prop_assert!(digests.is_empty());
    }

    #[test]
    fn prop_role_edit_serde_roundtrip_and_render_nonempty(
        edit in arb_role_edit(),
    ) {
        let rendered = edit.render();
        prop_assert!(!rendered.trim().is_empty());
        let json_res = serde_json::to_string(&edit);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let back: Result<RoleEdit, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(edit));
        }
    }
}
