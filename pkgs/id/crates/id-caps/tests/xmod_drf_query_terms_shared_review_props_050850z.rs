//! Property-based tests for `quota_cap::DrfScheduler`, `query_cap_terms`, and `shared_review`.
//!
//! Run 118 (`050850z`) additive cross-module `proptest` suite (`Refs #20785`, `Refs #4403`).

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::AgentId;
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceVector,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, OfferRefusal, SharedDecision, SharedEditQueue, SharedOp,
};
use id_caps::work_surfaces::{BoardDefinition, ItemDraft, SurfaceActor, WorkSurfaces};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const T0: u64 = 1_800_000_000;

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn mint_lease_and_root(
    grantor_seed: u8,
    root_seed: u8,
    holder_seed: u8,
    tenant_id: &str,
    limits: ResourceVector,
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Option<(LeaseToken, QuotaCapToken, [u8; 32], [u8; 32])> {
    let grantor = SigningKey::from_bytes(&[grantor_seed; 32]);
    let root_issuer = SigningKey::from_bytes(&[root_seed; 32]);
    let holder = SigningKey::from_bytes(&[holder_seed; 32]);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();

    let lease_id =
        LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    let lease = LeaseToken::sign(grant, &grantor).ok()?;
    let root = QuotaCapToken::issue_root(
        format!("tok-{tenant_id}-{nonce}"),
        tenant_id,
        limits,
        &lease,
        &grantor_pk,
        ttl_ms,
        &root_issuer,
        holder_pk,
    )
    .ok()?;
    Some((lease, root, grantor_pk, root_pk))
}

fn sample_graph(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn sample_snapshot_and_query(graph_byte: u8) -> Option<(Snapshot, Query)> {
    let g = sample_graph(graph_byte);
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [graph_byte.wrapping_add(1); 32],
        )),
        index: 0,
        graph: g,
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    let s = Variable::new("s").ok()?;
    let query = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    };
    Some((Snapshot::new(vec![assertion]), query))
}

fn setup_review_env() -> Option<(RoleRegistry, WorkSurfaces)> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [(3u8, "archivist-editor"), (5u8, "observer")] {
        if registry
            .grant(role, AgentId([byte; 32]), "owner", T0)
            .decision
            .is_err()
        {
            return None;
        }
    }
    let owner = SurfaceActor::owner("owner");
    let mut surfaces = WorkSurfaces::new(WORLD);
    surfaces
        .define_board(&owner, BoardDefinition::starter(BOARD), T0)
        .ok()?;
    Some((registry, surfaces))
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop::sample::select(vec![ReadMode::OneShot, ReadMode::Live])
}

fn arb_freshness() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..100_000).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

proptest! {
    #[test]
    fn drf_new_rejects_zero_dimension_and_conserves_capacity(
        c in 1u64..10_000,
        m in 1u64..10_000,
        s in 1u64..10_000,
        i in 1u64..10_000,
        e in 1u64..10_000,
        k in 1u64..10_000,
        zero_idx in 0usize..6,
    ) {
        let cap = vec6(c, m, s, i, e, k);
        let sched_res = DrfScheduler::new(cap);
        prop_assert!(sched_res.is_ok());
        if let Ok(sched) = sched_res {
            prop_assert_eq!(sched.pool_capacity(), cap);
            prop_assert_eq!(sched.pool_remaining(), cap);
            prop_assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
            prop_assert!(sched.conservation_invariant_holds());
        }

        let mut dims = [c, m, s, i, e, k];
        dims[zero_idx] = 0;
        let bad_cap = vec6(dims[0], dims[1], dims[2], dims[3], dims[4], dims[5]);
        prop_assert!(matches!(
            DrfScheduler::new(bad_cap),
            Err(QuotaCapError::ZeroPoolDimension { .. })
        ), "expected ZeroPoolDimension");
    }

    #[test]
    fn drf_schedule_conservation_and_tie_break(
        scale in 2u64..12,
        max_grants in 1usize..16,
    ) {
        let cap = vec6(scale * 10, scale * 10, scale * 10, scale * 10, scale * 10, scale * 10);
        let demand = vec6(2, 1, 1, 1, 1, 1);
        let limits = cap;
        let sched_res = DrfScheduler::new(cap);
        prop_assert!(sched_res.is_ok());
        let Ok(mut sched) = sched_res else {
            return Ok(());
        };

        let Some((lease_a, root_a, gpk_a, rpk_a)) =
            mint_lease_and_root(11, 12, 13, "alpha", limits, 60_000, 1, 1)
        else {
            prop_assert!(false);
            return Ok(());
        };
        let Some((lease_b, root_b, gpk_b, rpk_b)) =
            mint_lease_and_root(11, 12, 14, "beta", limits, 60_000, 1, 2)
        else {
            prop_assert!(false);
            return Ok(());
        };

        let Ok(win) = LocalLeaseWindow::new(1_000, 60_000) else { prop_assert!(false); return Ok(()); };
        let fence = LeaseFence::new(1);
        prop_assert!(sched
            .register_tenant("beta", &[root_b], &rpk_b, &lease_b, &gpk_b, win, fence, demand, 1_500)
            .is_ok());
        prop_assert!(sched
            .register_tenant("alpha", &[root_a], &rpk_a, &lease_a, &gpk_a, win, fence, demand, 1_500)
            .is_ok());

        let grants = sched.schedule_round(2_000, max_grants);
        prop_assert!(!grants.is_empty());
        prop_assert_eq!(grants[0].tenant_id.as_str(), "alpha");
        prop_assert!(sched.conservation_invariant_holds());

        let alloc_a = sched.tenant_allocated("alpha").unwrap_or(ResourceVector::ZERO);
        let alloc_b = sched.tenant_allocated("beta").unwrap_or(ResourceVector::ZERO);
        prop_assert_eq!(sched.unregister_tenant("alpha"), Ok(alloc_a));
        prop_assert_eq!(sched.unregister_tenant("beta"), Ok(alloc_b));
        prop_assert_eq!(sched.pool_remaining(), cap);
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn drf_revoke_fence_and_expiry_reclaim_idempotently(
        mode in 0u8..3,
        ttl_ms in 5_000u64..30_000,
    ) {
        let cap = vec6(100, 100, 100, 100, 100, 100);
        let demand = vec6(10, 10, 10, 10, 10, 10);
        let Ok(mut sched) = DrfScheduler::new(cap) else {
            prop_assert!(false);
            return Ok(());
        };
        let Some((lease, root, gpk, rpk)) =
            mint_lease_and_root(21, 22, 23, "tenant-x", cap, ttl_ms, 1, 7)
        else {
            prop_assert!(false);
            return Ok(());
        };
        let lease_id = lease.lease_id();
        let Ok(win) = LocalLeaseWindow::new(1_000, ttl_ms) else { prop_assert!(false); return Ok(()); };
        let fence = LeaseFence::new(1);
        prop_assert!(sched
            .register_tenant("tenant-x", &[root], &rpk, &lease, &gpk, win, fence, demand, 1_500)
            .is_ok());
        let grant = sched.schedule_next(2_000);
        prop_assert!(grant.is_some());
        prop_assert!(sched.conservation_invariant_holds());

        match mode {
            0 => {
                let first = sched.revoke_lease(&lease_id);
                prop_assert_eq!(first.len(), 1);
                prop_assert_eq!(first[0].reason, ReclaimReason::LeaseRevoked);
                prop_assert_eq!(first[0].reclaimed, demand);
                prop_assert!(sched.revoke_lease(&lease_id).is_empty());
                prop_assert_eq!(sched.is_tenant_active("tenant-x", 2_000), Ok(false));
            }
            1 => {
                let first = sched.advance_fence_epoch(&lease_id, 2);
                prop_assert!(first.is_ok());
                if let Ok(reclaimed) = first {
                    prop_assert_eq!(reclaimed.len(), 1);
                    prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
                    prop_assert_eq!(reclaimed[0].reclaimed, demand);
                }
                let second = sched.advance_fence_epoch(&lease_id, 2);
                prop_assert!(second.is_ok());
                if let Ok(reclaimed) = second {
                    prop_assert!(reclaimed.is_empty());
                }
            }
            _ => {
                let after = 1_000u64.saturating_add(ttl_ms).saturating_add(1);
                let first = sched.reclaim_expired(after);
                prop_assert_eq!(first.len(), 1);
                prop_assert_eq!(first[0].reason, ReclaimReason::LeaseExpired);
                prop_assert_eq!(first[0].reclaimed, demand);
                prop_assert!(sched.reclaim_expired(after).is_empty());
            }
        }
        prop_assert_eq!(sched.pool_remaining(), cap);
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn query_cap_terms_read_mode_and_freshness_lattice(
        m1 in arb_read_mode(),
        m2 in arb_read_mode(),
        m3 in arb_read_mode(),
        f1 in arb_freshness(),
        f2 in arb_freshness(),
        f3 in arb_freshness(),
    ) {
        prop_assert!(m1.covers(m1));
        if m1.covers(m2) && m2.covers(m3) {
            prop_assert!(m1.covers(m3));
        }
        prop_assert!(ReadMode::Live.covers(ReadMode::OneShot));
        prop_assert!(!ReadMode::OneShot.covers(ReadMode::Live));

        prop_assert!(freshness_narrows(f1, f1));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
        prop_assert!(freshness_narrows(f1, FreshnessContract::ServeAndName));
    }

    #[test]
    fn query_cap_terms_attenuate_monotone_and_rejects_widening(
        parent_exp in 100u64..10_000,
        child_exp in 100u64..10_000,
        parent_mode in arb_read_mode(),
        child_mode in arb_read_mode(),
        parent_fresh in arb_freshness(),
        child_fresh in arb_freshness(),
    ) {
        let Some((snap, query)) = sample_snapshot_and_query(7) else {
            prop_assert!(false);
            return Ok(());
        };
        let cap = QueryCap::issue_for_snapshot(sample_graph(7), &query, &snap, parent_exp);
        let parent = QueryCapTerms::new(cap, "notes", parent_fresh, parent_mode);

        let res = parent.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: Some(child_fresh),
            mode: Some(child_mode),
        });

        if child_exp > parent_exp {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))));
        } else if !freshness_narrows(child_fresh, parent_fresh) {
            prop_assert!(matches!(res, Err(TermsAttenuateError::LooserFreshness { .. })), "expected LooserFreshness");
        } else if !parent_mode.covers(child_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(child) = res {
                prop_assert_eq!(child.namespace.as_str(), "notes");
                prop_assert_eq!(child.mode, child_mode);
                prop_assert_eq!(child.freshness, child_fresh);
            }
        }
    }

    #[test]
    fn query_cap_terms_serve_checks_order_and_success(
        exp in 500u64..5_000,
        now_secs in 100u64..6_000,
        granted_mode in arb_read_mode(),
        requested_mode in arb_read_mode(),
        ns_match in any::<bool>(),
    ) {
        let Some((snap, query)) = sample_snapshot_and_query(9) else {
            prop_assert!(false);
            return Ok(());
        };
        let cap = QueryCap::issue_for_snapshot(sample_graph(9), &query, &snap, exp);
        let terms = QueryCapTerms::new(cap, "notes", FreshnessContract::ServeAndName, granted_mode);
        let view = PolicyView {
            namespace: if ns_match { "notes".to_owned() } else { "other".to_owned() },
            policy_revision: 1,
            journal_seq: 42,
            confirmed_at_ms: Some(10_000),
        };
        let ctx = ReadContext {
            view: &view,
            presented: None,
            requested: requested_mode,
            now_secs,
            now_ms: 10_000,
        };
        let res = serve_terms(&terms, &query, &snap, &Profile::INITIAL, ctx);
        if now_secs >= exp {
            prop_assert_eq!(res.err(), Some(TermsServeError::Cap(ServeError::Expired)));
        } else if !granted_mode.covers(requested_mode) {
            prop_assert_eq!(res.err(), Some(TermsServeError::LiveNotGranted));
        } else if !ns_match {
            prop_assert!(matches!(res, Err(TermsServeError::ViewNamespace { .. })), "expected ViewNamespace");
        } else {
            prop_assert!(res.is_ok());
            if let Ok(served) = res {
                prop_assert!(served.complete);
            }
        }
    }

    #[test]
    fn shared_review_offer_refusals_and_duplicate_guard(
        title in "[a-zA-Z0-9 ]{1,24}",
        ttl_secs in 10u64..3_600,
    ) {
        let Some((registry, mut surfaces)) = setup_review_env() else {
            prop_assert!(false);
            return Ok(());
        };
        let mut queue = SharedEditQueue::new(ttl_secs);
        let draft = ItemDraft {
            title,
            ..ItemDraft::default()
        };
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft.clone(),
        };

        // Non-agent actor is refused
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &SurfaceActor::owner("owner"), op.clone(), T0),
            Err(OfferRefusal::NotAnAgent)
        );
        prop_assert_eq!(OfferRefusal::NotAnAgent.code(), "not_an_agent");

        // Observer has queueing off
        let observer = SurfaceActor::agent(AgentId([5u8; 32]), "observer");
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &observer, op.clone(), T0),
            Err(OfferRefusal::QueueingOff)
        );

        // Archivist-editor before refusal fails NotACeilingRefusal
        let editor = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &editor, op.clone(), T0),
            Err(OfferRefusal::NotACeilingRefusal)
        );

        // Trigger a real not_permitted refusal on the board
        let err = surfaces.create_item(&registry, &editor, BOARD, draft, T0);
        prop_assert!(err.is_err());

        let held = queue.offer(&surfaces, &registry, "owner", &editor, op.clone(), T0);
        prop_assert!(held.is_ok());
        if let Ok(req_id) = held {
            prop_assert_eq!(
                queue.offer(&surfaces, &registry, "owner", &editor, op, T0),
                Err(OfferRefusal::AlreadyHeld { request_id: req_id })
            );
        }
    }

    #[test]
    fn shared_review_one_shot_approve_deny_and_non_owner_guard(
        title in "[a-zA-Z0-9]{1,20}",
        do_approve in any::<bool>(),
    ) {
        let Some((registry, mut surfaces)) = setup_review_env() else {
            prop_assert!(false);
            return Ok(());
        };
        let mut queue = SharedEditQueue::new(600);
        let editor = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        let draft = ItemDraft {
            title,
            ..ItemDraft::default()
        };
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft.clone(),
        };
        let _ = surfaces.create_item(&registry, &editor, BOARD, draft, T0);
        let Ok(req_id) = queue.offer(&surfaces, &registry, "owner", &editor, op, T0) else {
            prop_assert!(false);
            return Ok(());
        };

        // Non-owner cannot decide
        prop_assert!(matches!(
            queue.deny(req_id, "intruder", T0 + 1),
            Err(DecideError::NotOwner { .. })
        ), "expected NotOwner");
        prop_assert_eq!(DecideError::NotPending.code(), "not_pending");

        if do_approve {
            let outcome = queue.approve(req_id, "owner", &mut surfaces, &registry, T0 + 1);
            prop_assert!(outcome.is_ok());
            prop_assert_eq!(
                queue.approve(req_id, "owner", &mut surfaces, &registry, T0 + 2),
                Err(DecideError::NotPending)
            );
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert!(matches!(
                queue.resolutions()[0].decision,
                SharedDecision::Approved { executed: true, .. }
            ), "expected Approved");
        } else {
            prop_assert_eq!(queue.deny(req_id, "owner", T0 + 1), Ok(()));
            prop_assert_eq!(queue.deny(req_id, "owner", T0 + 2), Err(DecideError::NotPending));
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert_eq!(queue.resolutions()[0].decision.clone(), SharedDecision::Denied);
        }
        prop_assert!(queue.pending().is_empty());
    }

    #[test]
    fn shared_review_ttl_expiry_and_saturating_deadline(
        ttl_secs in 1u64..10_000,
        delta in 0u64..20_000,
    ) {
        let Some((registry, mut surfaces)) = setup_review_env() else {
            prop_assert!(false);
            return Ok(());
        };
        let mut queue = SharedEditQueue::new(ttl_secs);
        let editor = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        let draft = ItemDraft {
            title: "ttl-item".to_owned(),
            ..ItemDraft::default()
        };
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft.clone(),
        };
        let _ = surfaces.create_item(&registry, &editor, BOARD, draft, T0);
        let Ok(req_id) = queue.offer(&surfaces, &registry, "owner", &editor, op, T0) else {
            prop_assert!(false);
            return Ok(());
        };
        let exp = T0.saturating_add(ttl_secs);
        prop_assert_eq!(queue.pending()[0].expires_at, exp);

        let check_at = T0.saturating_add(delta);
        let expired_ids = queue.expire(check_at);
        if check_at >= exp {
            prop_assert_eq!(expired_ids, vec![req_id]);
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions()[0].decision.clone(), SharedDecision::Expired);
        } else {
            prop_assert!(expired_ids.is_empty());
            prop_assert_eq!(queue.pending().len(), 1);
        }
    }
}
