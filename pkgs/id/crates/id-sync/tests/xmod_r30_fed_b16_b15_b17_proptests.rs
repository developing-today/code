//! Property-based tests for `b16_fanout_budget`, `b15_peer_priority`, and `b17_query_grants` (Run 30).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b17_query_grants::{
    HOP_CEILING, ORIGIN_QUERY_DOMAIN, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #[test]
    fn b16_scoped_ledger_reserve_use_close_conserves_budget(
        cap in 10u64..10_000,
        want in 1u64..5_000,
        use_frac in 0u64..100,
        res_id in any::<[u8; 32]>(),
        now in 100u64..1_000,
        ttl in 10u64..500
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want);
        let expires_at = now + ttl;

        // Missing Scope::Node must always be refused.
        let missing_node = ledger.reserve(
            res_id,
            vec.clone(),
            vec![Scope::Requester("alice".to_owned())],
            expires_at,
            now,
        );
        prop_assert_eq!(missing_node, Err(BudgetError::MissingNodeScope));

        // Duplicate Scope::Node must always be refused.
        let dup_node = ledger.reserve(
            res_id,
            vec.clone(),
            vec![Scope::Node, Scope::Node],
            expires_at,
            now,
        );
        prop_assert_eq!(dup_node, Err(BudgetError::DuplicateScope(Scope::Node)));

        let res = ledger.reserve(res_id, vec.clone(), vec![Scope::Node], expires_at, now);
        if want > cap {
            prop_assert_eq!(res, Err(BudgetError::OverCap(Scope::Node, Dimension::Work)));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        } else {
            prop_assert_eq!(res, Ok(vec.clone()));
            prop_assert!(ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

            // Idempotent retry with identical binding returns Ok without double-holding.
            let retry = ledger.reserve(res_id, vec, vec![Scope::Node], expires_at, now);
            prop_assert!(retry.is_ok());
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

            let spend = (want * use_frac) / 100;
            if spend > 0 {
                let mut delta = Vector::new();
                delta.insert(Dimension::Work, spend);
                ledger.record_use(&res_id, &delta, now).map_err(failed("record_use within reservation"))?;
            }
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), spend);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want - spend);

            let returned = ledger.close(&res_id).map_err(failed("close reservation"))?;
            prop_assert!(!ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), spend);
            prop_assert_eq!(returned.get(&Dimension::Work).copied().unwrap_or(0), want - spend);
        }
    }

    #[test]
    fn b16_child_allocator_enforces_hop_decrement_and_non_overcommit(
        req_id in any::<[u8; 32]>(),
        parent_hops in 1u64..8,
        parent_work in 10u64..1_000,
        child_work in 1u64..1_200,
        deadline in 500u64..5_000
    ) {
        let mut vector = Vector::new();
        vector.insert(Dimension::Hops, parent_hops);
        vector.insert(Dimension::Work, parent_work);
        // Production allocate charges 1 PeerSlot per forward, so the parent
        // grant must carry PeerSlots (else OutsideGrant(PeerSlots)).
        vector.insert(Dimension::PeerSlots, 4);
        let grant = Grant {
            request_id: RequestId(req_id),
            vector,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Requesting >= parent_hops must fail with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        too_deep.insert(Dimension::Work, 1);
        prop_assert_eq!(alloc.allocate("child-deep", too_deep, 100), Err(AllocError::TooDeep));

        // Expired timestamp must fail with Expired.
        let mut valid_child = Vector::new();
        valid_child.insert(Dimension::Hops, parent_hops - 1);
        valid_child.insert(Dimension::Work, child_work);
        valid_child.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            alloc.allocate("child-exp", valid_child.clone(), deadline),
            Err(AllocError::Expired)
        );

        let res = alloc.allocate("child-a", valid_child, 100);
        if child_work > parent_work {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::Work)));
        } else {
            let child_grant = res.map_err(failed("valid child allocation"))?;
            prop_assert_eq!(child_grant.request_id, RequestId(req_id));
            prop_assert_eq!(child_grant.deadline, deadline);
            prop_assert_eq!(
                alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
                parent_work - child_work
            );
        }
    }

    #[test]
    fn b17_domain_separators_are_distinct_and_hop_ceiling_bounded(_dummy in 0u8..4) {
        let domains = [
            ORIGIN_QUERY_DOMAIN,
            RELAY_GRANT_DOMAIN,
            RESPONSE_DOMAIN,
            RECEIPT_DOMAIN,
        ];
        for i in 0..domains.len() {
            prop_assert!(!domains[i].is_empty());
            for j in (i + 1)..domains.len() {
                prop_assert_ne!(domains[i], domains[j]);
            }
        }
        prop_assert_eq!(HOP_CEILING, 8);
    }
}
