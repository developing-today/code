//! Property-based tests covering `id_caps::quota_cap::token`,
//! `id_caps::query_cap`, and `id_caps::task_delegation` invariants and
//! cross-module composition.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_path,
};
use id_caps::quota_cap::{QuotaCapError, ResourceVector};
use id_caps::quota_cap::{QuotaCapToken, is_valid_subscope, verify_chain};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, MAX_REASON_BYTES, TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const TEST_WORLD: &str = "studio";
const TEST_BOARD: &str = "work";
const BASE_TS: u64 = 1_800_000_000;

fn graph_id(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn envelope_id(byte: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn make_assertion(graph_byte: u8, rec_byte: u8, obj_byte: u8) -> StoredAssertion {
    StoredAssertion {
        record: envelope_id(rec_byte),
        index: 0,
        graph: graph_id(graph_byte),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![obj_byte]),
        ),
        source_record: None,
    }
}

fn make_query(graph_byte: u8, var_name: &str) -> Result<Query, TestCaseError> {
    let var = Variable::new(var_name)
        .map_err(|err| TestCaseError::fail(format!("variable init: {err:?}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id(graph_byte)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, TestCaseError> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let digest_byte = u8::try_from((nonce % 250) + 1).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: String::from("hub"),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [digest_byte; 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor)
        .map_err(|err| TestCaseError::fail(format!("lease sign: {err:?}")))
}

fn make_vector(fuel: u64, mem: u64, storage: u64, slots: u64) -> ResourceVector {
    ResourceVector {
        compute_fuel: fuel,
        memory_bytes: mem,
        storage_bytes: storage,
        ingress_bandwidth_bps: 1_024,
        egress_bandwidth_bps: 1_024,
        concurrent_slots: slots,
    }
}

fn setup_delegation_world() -> Result<(RoleRegistry, WorkSurfaces, TaskDelegation), TestCaseError> {
    let mut registry = RoleRegistry::new(TEST_WORLD);
    registry.install_starters("owner", BASE_TS);
    let participant_def = registry
        .record("participant")
        .ok_or_else(|| TestCaseError::fail(String::from("missing participant starter role")))?
        .definition
        .clone();
    let mut reviewer = participant_def;
    reviewer.name = String::from("reviewer");
    if registry
        .upsert(reviewer, "owner", BASE_TS)
        .decision
        .is_err()
    {
        return Err(TestCaseError::fail(String::from("reviewer upsert failed")));
    }
    for (byte, role) in [
        (1_u8, "participant"),
        (2_u8, "participant"),
        (4_u8, "reviewer"),
        (5_u8, "observer"),
    ] {
        if registry
            .grant(role, AgentId([byte; 32]), "owner", BASE_TS)
            .decision
            .is_err()
        {
            return Err(TestCaseError::fail(String::from("role grant failed")));
        }
    }
    let mut surfaces = WorkSurfaces::new(TEST_WORLD);
    surfaces
        .define_board(
            &SurfaceActor::owner("owner"),
            delegation_board(TEST_BOARD),
            BASE_TS,
        )
        .map_err(|err| TestCaseError::fail(format!("define_board: {err:?}")))?;
    Ok((registry, surfaces, TaskDelegation::new(TEST_WORLD)))
}

fn make_agent_ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        TEST_WORLD,
        role,
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        BASE_TS,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn quota_token_subscope_delimiter_guard_and_prefix_escape_rejection(
        parent in "[a-z][a-z0-9_-]{1,16}",
        child_seg in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assert!(is_valid_subscope(&parent, &parent));
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}/{child_seg}")), "expected condition to hold");
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}:{child_seg}")), "expected condition to hold");

        // Prefix-collision escape without '/' or ':' delimiter must be rejected.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}{child_seg}")), "expected condition to hold");
        // Trailing delimiter with empty suffix must be rejected.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}/")), "expected condition to hold");
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}:")), "expected condition to hold");
        // Empty parent or child must be rejected.
        prop_assert!(!is_valid_subscope("", &parent));
        prop_assert!(!is_valid_subscope(&parent, ""));
    }

    #[test]
    fn quota_token_cbor_roundtrip_and_monotonic_attenuation_chain(
        grantor_seed in any::<[u8; 32]>(),
        root_seed in any::<[u8; 32]>(),
        holder_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        lease_ttl in 5_000_u64..100_000,
        child_frac in 1_u64..=99,
        anchor in 1_000_u64..50_000,
        epoch in 1_u64..500,
        nonce in 1_u64..10_000,
    ) {
        let grantor = SigningKey::from_bytes(&grantor_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let holder_key = SigningKey::from_bytes(&holder_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_key.verifying_key().to_bytes();
        let holder_pk = holder_key.verifying_key().to_bytes();
        let leaf_pk = leaf_key.verifying_key().to_bytes();

        let lease = mint_lease(&grantor, holder_pk, lease_ttl, epoch, nonce)?;
        let root_limits = make_vector(10_000, 65_536, 131_072, 16);
        let root = QuotaCapToken::issue_root(
            "tok-root",
            "tenant:alpha",
            root_limits,
            &lease,
            &grantor_pk,
            lease_ttl,
            &root_key,
            holder_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root: {err:?}")))?;

        let root_cbor = root
            .encode_canonical_cbor()
            .map_err(|err| TestCaseError::fail(format!("encode root: {err:?}")))?;
        let decoded_root = QuotaCapToken::decode_canonical_cbor(&root_cbor)
            .map_err(|err| TestCaseError::fail(format!("decode root: {err:?}")))?;
        prop_assert_eq!(decoded_root, root.clone());
        prop_assert_eq!(root.verify_self(), Ok(()));

        let child_ttl = ((lease_ttl * child_frac) / 100).max(1).min(lease_ttl);
        let child_limits = make_vector(5_000, 32_768, 65_536, 8);
        let child = root
            .attenuate(
                "tok-child",
                "tenant:alpha/sub",
                child_limits,
                child_ttl,
                &holder_key,
                leaf_pk,
            )
            .map_err(|err| TestCaseError::fail(format!("attenuate: {err:?}")))?;

        let child_cbor = child
            .encode_canonical_cbor()
            .map_err(|err| TestCaseError::fail(format!("encode child: {err:?}")))?;
        let decoded_child = QuotaCapToken::decode_canonical_cbor(&child_cbor)
            .map_err(|err| TestCaseError::fail(format!("decode child: {err:?}")))?;
        prop_assert_eq!(decoded_child, child.clone());

        let window = LocalLeaseWindow::new(anchor, lease_ttl)
            .map_err(|err| TestCaseError::fail(format!("window: {err:?}")))?;
        let fence = LeaseFence::new(epoch);
        let chain = [root, child];

        let live_now = anchor.saturating_add(child_ttl - 1);
        let verified = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            live_now,
        );
        prop_assert!(verified.is_ok());

        let expired_now = anchor.saturating_add(child_ttl);
        let expired = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            expired_now,
        );
        prop_assert!(matches!(expired, Err(QuotaCapError::LeaseExpired { .. })), "expected LeaseExpired");
    }

    #[test]
    fn quota_token_rejects_widening_and_revocation_in_chain(
        grantor_seed in any::<[u8; 32]>(),
        root_seed in any::<[u8; 32]>(),
        holder_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        extra_fuel in 1_u64..5_000,
        extra_ttl in 1_u64..5_000,
    ) {
        let grantor = SigningKey::from_bytes(&grantor_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let holder_key = SigningKey::from_bytes(&holder_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_key.verifying_key().to_bytes();
        let holder_pk = holder_key.verifying_key().to_bytes();
        let leaf_pk = leaf_key.verifying_key().to_bytes();

        let lease_ttl = 20_000_u64;
        let lease = mint_lease(&grantor, holder_pk, lease_ttl, 1, 42)?;
        let root_limits = make_vector(1_000, 4_096, 8_192, 4);
        let root = QuotaCapToken::issue_root(
            "tok-root",
            "tenant:beta",
            root_limits,
            &lease,
            &grantor_pk,
            10_000,
            &root_key,
            holder_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root: {err:?}")))?;

        let wide_limits = make_vector(1_000_u64.saturating_add(extra_fuel), 4_096, 8_192, 4);
        let err_limit = root.attenuate(
            "tok-wide-limit",
            "tenant:beta/sub",
            wide_limits,
            5_000,
            &holder_key,
            leaf_pk,
        );
        prop_assert!(matches!(err_limit, Err(QuotaCapError::LimitWidening { .. })), "expected LimitWidening");

        let err_ttl = root.attenuate(
            "tok-wide-ttl",
            "tenant:beta/sub",
            root_limits,
            10_000_u64.saturating_add(extra_ttl),
            &holder_key,
            leaf_pk,
        );
        prop_assert!(matches!(err_ttl, Err(QuotaCapError::TtlWidening { .. })), "expected TtlWidening");

        let err_scope = root.attenuate(
            "tok-escape-scope",
            "tenant:beta-admin",
            root_limits,
            5_000,
            &holder_key,
            leaf_pk,
        );
        prop_assert!(matches!(err_scope, Err(QuotaCapError::ScopeWidening { .. })), "expected ScopeWidening");

        let window = LocalLeaseWindow::new(1_000, lease_ttl)
            .map_err(|err| TestCaseError::fail(format!("window: {err:?}")))?;
        let fence = LeaseFence::new(1);
        let chain = [root];
        let revoked = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| true,
            1_500,
        );
        prop_assert!(matches!(revoked, Err(QuotaCapError::LeaseRevoked { .. })), "expected LeaseRevoked");
    }

    #[test]
    fn query_cap_attenuation_monotonic_expiry_and_unique_id(
        expires_at in 100_u64..100_000,
        shrink in 1_u64..100,
        extend in 1_u64..100,
        now in 0_u64..100_200,
    ) {
        let snap = Snapshot::new(vec![make_assertion(7, 1, 30)]);
        let query = make_query(7, "s")?;
        let cap = QueryCap::issue_for_snapshot(graph_id(7), &query, &snap, expires_at);

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        let earlier = expires_at.saturating_sub(shrink);
        let narrowed = cap.attenuate(earlier);
        prop_assert!(narrowed.is_ok());
        if let Ok(att) = narrowed {
            prop_assert_eq!(att.expires_at, earlier);
            prop_assert_eq!(att.graph, cap.graph);
            prop_assert_eq!(att.query_digest, cap.query_digest);
            prop_assert_eq!(att.frontier_pin, cap.frontier_pin);
            if earlier < expires_at {
                prop_assert_ne!(att.id(), cap.id());
            }
        }

        let later = expires_at.saturating_add(extend);
        let widened = cap.attenuate(later);
        prop_assert_eq!(
            widened,
            Err(AttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: later,
            })
        );
    }

    #[test]
    fn query_cap_serve_order_and_graph_isolation(
        expires_at in 500_u64..50_000,
        delta_before in 1_u64..400,
        delta_after in 0_u64..400,
    ) {
        let snap = Snapshot::new(vec![make_assertion(7, 1, 30), make_assertion(8, 2, 40)]);
        let query_g7 = make_query(7, "s")?;
        let query_g8 = make_query(8, "s")?;
        let cap = QueryCap::issue_for_snapshot(graph_id(7), &query_g7, &snap, expires_at);

        let live_now = expires_at.saturating_sub(delta_before);
        let page = serve(&cap, &query_g7, &snap, &Profile::INITIAL, live_now);
        prop_assert!(page.is_ok());
        if let Ok(p) = page {
            prop_assert_eq!(p.rows.len(), 1);
            prop_assert!(p.complete);
        }

        let exp_now = expires_at.saturating_add(delta_after);
        prop_assert_eq!(
            serve(&cap, &query_g7, &snap, &Profile::INITIAL, exp_now),
            Err(ServeError::Expired)
        );
        prop_assert_eq!(
            serve(&cap, &query_g8, &snap, &Profile::INITIAL, live_now),
            Err(ServeError::DigestMismatch)
        );

        // Mutating an unrelated graph (graph 8) does not invalidate graph 7's frontier pin.
        let snap_other_mutated = Snapshot::new(vec![
            make_assertion(7, 1, 30),
            make_assertion(8, 2, 40),
            make_assertion(8, 3, 50),
        ]);
        prop_assert!(serve(&cap, &query_g7, &snap_other_mutated, &Profile::INITIAL, live_now).is_ok());

        // Mutating graph 7 invalidates graph 7's frontier pin.
        let snap_g7_mutated = Snapshot::new(vec![
            make_assertion(7, 1, 30),
            make_assertion(7, 4, 60),
            make_assertion(8, 2, 40),
        ]);
        prop_assert_eq!(
            serve(&cap, &query_g7, &snap_g7_mutated, &Profile::INITIAL, live_now),
            Err(ServeError::FrontierMismatch)
        );
    }

    #[test]
    fn query_path_cap_subset_attenuation_and_serve_path(
        expires_at in 500_u64..50_000,
        shrink in 1_u64..200,
    ) {
        let snap = Snapshot::new(vec![make_assertion(7, 1, 30)]);
        let q1 = make_query(7, "s")?;
        let q2 = make_query(7, "t")?;

        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(graph_id(7), &[], &snap, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        let path_cap = QueryPathCap::issue_for_snapshot(
            graph_id(7),
            &[q1.clone(), q2.clone()],
            &snap,
            expires_at,
        )
        .map_err(|err| TestCaseError::fail(format!("path issue: {err:?}")))?;

        prop_assert!(path_cap.names(&q1));
        prop_assert!(path_cap.names(&q2));

        prop_assert_eq!(
            path_cap.attenuate(&[], expires_at),
            Err(PathAttenuateError::EmptySubset)
        );
        let foreign = [0xAA_u8; 32];
        prop_assert_eq!(
            path_cap.attenuate(&[foreign], expires_at),
            Err(PathAttenuateError::NotInSet { digest: foreign })
        );
        prop_assert_eq!(
            path_cap.attenuate(&[q1.digest()], expires_at + 1),
            Err(PathAttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: expires_at + 1,
            })
        );

        let narrowed = path_cap
            .attenuate(&[q1.digest()], expires_at.saturating_sub(shrink))
            .map_err(|err| TestCaseError::fail(format!("path attenuate: {err:?}")))?;
        let live_now = narrowed.expires_at.saturating_sub(1);
        prop_assert!(serve_path(&narrowed, &q1, &snap, &Profile::INITIAL, live_now).is_ok());
        prop_assert_eq!(
            serve_path(&narrowed, &q2, &snap, &Profile::INITIAL, live_now),
            Err(ServeError::DigestNotInSet)
        );
    }

    #[test]
    fn task_delegation_assignee_role_and_claim_lifecycle(
        title_suffix in "[a-z0-9]{2,12}",
        budget_calls in 3_u64..20,
    ) {
        let (registry, mut surfaces, mut delegation) = setup_delegation_world()?;
        let owner = SurfaceActor::owner("owner");
        let p1 = SurfaceActor::agent(AgentId([1_u8; 32]), "participant");
        let obs = SurfaceActor::agent(AgentId([5_u8; 32]), "observer");
        let mut p1_ledger = make_agent_ledger(1, "participant", budget_calls);
        let mut obs_ledger = make_agent_ledger(5, "observer", budget_calls);

        let draft = ItemDraft {
            title: format!("task-{title_suffix}"),
            description: String::from("audit work"),
            ..ItemDraft::default()
        };
        let item_id = delegation
            .create(
                &mut surfaces,
                &registry,
                &owner,
                None,
                TEST_BOARD,
                draft,
                Assignee::role("participant"),
                BASE_TS + 1,
            )
            .map_err(|err| TestCaseError::fail(format!("create: {err:?}")))?;

        // Observer cannot claim a task assigned to participant; charges nothing.
        let obs_claim = delegation.claim(
            &mut surfaces,
            &registry,
            &obs,
            Some(&mut obs_ledger),
            TEST_BOARD,
            item_id,
            1,
            BASE_TS + 2,
        );
        prop_assert_eq!(obs_claim, Err(DelegationError::NotAssignee));

        // Participant claims and transitions to in-progress.
        let claim_res = delegation.claim(
            &mut surfaces,
            &registry,
            &p1,
            Some(&mut p1_ledger),
            TEST_BOARD,
            item_id,
            1,
            BASE_TS + 3,
        );
        prop_assert_eq!(claim_res, Ok(()));
        prop_assert_eq!(
            delegation.assignment(TEST_BOARD, item_id).and_then(|a| a.claimant.as_ref()),
            Some(&p1)
        );

        let moved = delegation.transition(
            &mut surfaces,
            &registry,
            &p1,
            Some(&mut p1_ledger),
            TEST_BOARD,
            item_id,
            "in-progress",
            2,
            BASE_TS + 4,
        );
        prop_assert!(moved.is_ok());

        let last_event = delegation.events().last();
        prop_assert!(last_event.is_some());
        if let Some(ev) = last_event {
            prop_assert_eq!(ev.charged, TASK_ACT_CHARGE);
            prop_assert_eq!(ev.outcome.as_str(), "executed");
        }
    }

    #[test]
    fn task_delegation_ledger_mismatch_exhaustion_and_owner_release(
        reason_len in 1_usize..48,
    ) {
        let (registry, mut surfaces, mut delegation) = setup_delegation_world()?;
        let owner = SurfaceActor::owner("owner");
        let p1 = SurfaceActor::agent(AgentId([1_u8; 32]), "participant");
        let mut wrong_ledger = make_agent_ledger(2, "participant", 10);
        let mut empty_ledger = make_agent_ledger(1, "participant", 0);
        let mut good_ledger = make_agent_ledger(1, "participant", 10);

        let item_id = delegation
            .create(
                &mut surfaces,
                &registry,
                &owner,
                None,
                TEST_BOARD,
                ItemDraft {
                    title: String::from("release-target"),
                    description: String::from("body"),
                    ..ItemDraft::default()
                },
                Assignee::role("participant"),
                BASE_TS + 1,
            )
            .map_err(|err| TestCaseError::fail(format!("create: {err:?}")))?;

        // Wrong agent ledger -> LedgerMismatch.
        prop_assert_eq!(
            delegation.claim(
                &mut surfaces,
                &registry,
                &p1,
                Some(&mut wrong_ledger),
                TEST_BOARD,
                item_id,
                1,
                BASE_TS + 2,
            ),
            Err(DelegationError::LedgerMismatch)
        );

        // Exhausted ledger -> QuotaExhausted.
        let exh = delegation.claim(
            &mut surfaces,
            &registry,
            &p1,
            Some(&mut empty_ledger),
            TEST_BOARD,
            item_id,
            1,
            BASE_TS + 3,
        );
        prop_assert!(matches!(exh, Err(DelegationError::QuotaExhausted(_))));

        // Valid claim, then test owner_release guards.
        prop_assert_eq!(
            delegation.claim(
                &mut surfaces,
                &registry,
                &p1,
                Some(&mut good_ledger),
                TEST_BOARD,
                item_id,
                1,
                BASE_TS + 4,
            ),
            Ok(())
        );
        prop_assert_eq!(
            delegation.owner_release(&mut surfaces, &registry, &p1, TEST_BOARD, item_id, "parked", BASE_TS + 5),
            Err(DelegationError::NotOwner)
        );
        prop_assert_eq!(
            delegation.owner_release(&mut surfaces, &registry, &owner, TEST_BOARD, item_id, "   ", BASE_TS + 6),
            Err(DelegationError::BadReason)
        );
        let too_long = "x".repeat(MAX_REASON_BYTES + 1);
        prop_assert_eq!(
            delegation.owner_release(&mut surfaces, &registry, &owner, TEST_BOARD, item_id, &too_long, BASE_TS + 7),
            Err(DelegationError::BadReason)
        );

        let valid_reason = "r".repeat(reason_len);
        prop_assert_eq!(
            delegation.owner_release(&mut surfaces, &registry, &owner, TEST_BOARD, item_id, &valid_reason, BASE_TS + 8),
            Ok(())
        );
        prop_assert_eq!(
            delegation.assignment(TEST_BOARD, item_id).and_then(|a| a.claimant.as_ref()),
            None
        );
    }

    #[test]
    fn cross_module_quota_query_delegation_composition(
        grantor_seed in any::<[u8; 32]>(),
        root_seed in any::<[u8; 32]>(),
        holder_seed in any::<[u8; 32]>(),
        epoch in 1_u64..100,
    ) {
        let grantor = SigningKey::from_bytes(&grantor_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let holder_key = SigningKey::from_bytes(&holder_seed);

        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_key.verifying_key().to_bytes();
        let holder_pk = holder_key.verifying_key().to_bytes();

        let lease = mint_lease(&grantor, holder_pk, 30_000, epoch, 7)?;
        let token = QuotaCapToken::issue_root(
            "tok-bridge",
            "world:studio",
            make_vector(5_000, 32_768, 65_536, 4),
            &lease,
            &grantor_pk,
            15_000,
            &root_key,
            holder_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root: {err:?}")))?;
        let window = LocalLeaseWindow::new(1_000, 30_000)
            .map_err(|err| TestCaseError::fail(format!("window: {err:?}")))?;
        let fence = LeaseFence::new(epoch);
        prop_assert!(verify_chain(&[token], &root_pk, &lease, &grantor_pk, &window, &fence, |_| false, 5_000).is_ok());

        let snap = Snapshot::new(vec![make_assertion(7, 1, 30)]);
        let query = make_query(7, "s")?;
        let qcap = QueryCap::issue_for_snapshot(graph_id(7), &query, &snap, BASE_TS + 1_000);
        prop_assert!(serve(&qcap, &query, &snap, &Profile::INITIAL, BASE_TS + 100).is_ok());

        let (registry, mut surfaces, mut delegation) = setup_delegation_world()?;
        let owner = SurfaceActor::owner("owner");
        let p1 = SurfaceActor::agent(AgentId([1_u8; 32]), "participant");
        let mut p1_ledger = make_agent_ledger(1, "participant", 5);
        let item_id = delegation
            .create(
                &mut surfaces,
                &registry,
                &owner,
                None,
                TEST_BOARD,
                ItemDraft {
                    title: String::from("bridge-item"),
                    description: String::from("composed check"),
                    ..ItemDraft::default()
                },
                Assignee::role("participant"),
                BASE_TS + 1,
            )
            .map_err(|err| TestCaseError::fail(format!("create: {err:?}")))?;
        prop_assert_eq!(
            delegation.claim(
                &mut surfaces,
                &registry,
                &p1,
                Some(&mut p1_ledger),
                TEST_BOARD,
                item_id,
                1,
                BASE_TS + 2,
            ),
            Ok(())
        );
    }
}
