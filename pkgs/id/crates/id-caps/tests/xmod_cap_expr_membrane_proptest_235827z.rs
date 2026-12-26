//! Cross-module property-based tests coupling `cap_expr` and `membrane`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:58:27Z
//! - Timestamp (America/Chicago): 2026-12-25T17:58:27-06:00
//! - Seed: `Gemini|2026-12-25T23:58:27Z|2026-12-25T17:58:27-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    collect_referenced_caps, evaluate_requirements, validate_requirements_doc,
};
use id_caps::membrane::{Boundary, HandleId, Membrane};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("http.fetch".to_owned()),
        Just("time.now".to_owned()),
        Just("chat.say".to_owned()),
        Just("client.notify".to_owned()),
    ]
}

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

proptest! {
    /// `CapExpr` tree metrics (`depth`, `node_count`, `referenced_caps`) and
    /// `evaluate_requirements` satisfy monotonicity: offering all required caps
    /// satisfies the doc, while denying any required atom in `user_denied`
    /// causes evaluation to fail.
    #[test]
    fn cap_expr_evaluation_and_user_deny_invariants(
        caps in prop::collection::btree_set(arb_cap_name(), 1..=4),
        release_digest in "[a-f0-9]{16,32}",
    ) {
        let atoms: Vec<CapExpr> = caps.iter().cloned().map(CapExpr::atom).collect();
        let expr = CapExpr::AllOf(atoms);
        prop_assert_eq!(expr.depth(), 2);
        prop_assert_eq!(expr.node_count(), 1 + caps.len());
        prop_assert_eq!(collect_referenced_caps(&expr), caps.clone());

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        prop_assert!(validate_requirements_doc(&doc).is_ok());

        let offer = CapOfferSet::from_owned_names(caps.iter().cloned());
        let empty_denied = BTreeSet::new();
        let ctx_ok = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer,
            client_offers: &offer,
            user_denied: &empty_denied,
            release_digest: &release_digest,
        };
        let ok_outcome = evaluate_requirements(&doc, &ctx_ok);
        prop_assert!(ok_outcome.is_satisfied());
        prop_assert!(ok_outcome.agreement_digest_hex().is_some());

        // Denying any single required capability must fail satisfaction.
        if let Some(first_cap) = caps.iter().next().cloned() {
            let mut denied = BTreeSet::new();
            denied.insert(first_cap);
            let ctx_denied = EvalContext {
                registry: &PROVIDER_REGISTRY,
                host_ceiling: &offer,
                client_offers: &offer,
                user_denied: &denied,
                release_digest: &release_digest,
            };
            let denied_outcome = evaluate_requirements(&doc, &ctx_denied);
            prop_assert!(!denied_outcome.is_satisfied());
        }
    }

    /// `Membrane` transitive revocation invalidates the root and every derived
    /// descendant in one call, preserves `live_count + revoked_count == len`,
    /// prevents derivation from revoked handles, and is idempotent on repeat.
    #[test]
    fn membrane_transitive_revocation_and_counting_invariants(
        cap in arb_cap_name(),
        boundaries in prop::collection::vec(arb_boundary(), 1..=8),
    ) {
        let mut membrane = Membrane::new();
        prop_assert!(membrane.is_empty());

        let root = membrane.grant(&cap);
        prop_assert!(membrane.is_root(root));
        prop_assert_eq!(membrane.depth(root), Some(0));

        let mut chain = vec![root];
        let mut parent = root;
        for (idx, b) in boundaries.iter().copied().enumerate() {
            prop_assert_eq!(b.is_in_process(), !b.is_external());
            prop_assert!(!b.as_str().is_empty());

            let child = membrane.derive(parent, b, &cap);
            prop_assert!(child.is_ok());
            if let Ok(cid) = child {
                prop_assert_eq!(membrane.parent(cid), Some(parent));
                prop_assert_eq!(membrane.boundary(cid), Some(b));
                prop_assert_eq!(membrane.depth(cid), Some(idx + 1));
                chain.push(cid);
                parent = cid;
            }
        }

        let total = chain.len();
        prop_assert_eq!(membrane.len(), total);
        prop_assert_eq!(membrane.live_count(), total);
        prop_assert_eq!(membrane.revoked_count(), 0);

        let revoked = membrane.revoke(root);
        prop_assert!(revoked.is_ok());
        if let Ok(inv) = revoked {
            prop_assert_eq!(inv.len(), total);
            for h in &chain {
                prop_assert!(inv.contains(h));
                prop_assert!(!membrane.is_live(*h));
                prop_assert!(membrane.check(*h).is_err());
            }
        }
        prop_assert_eq!(membrane.live_count(), 0);
        prop_assert_eq!(membrane.revoked_count(), total);
        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());

        // Repeat revocation is idempotent (empty invalidated set).
        prop_assert_eq!(membrane.revoke(root).ok(), Some(BTreeSet::new()));
        // Cannot derive from a revoked handle.
        prop_assert!(membrane.derive(root, Boundary::Embed, &cap).is_err());
        // Unknown handle fails closed.
        prop_assert!(membrane.revoke(HandleId(u64::MAX)).is_err());
    }
}
