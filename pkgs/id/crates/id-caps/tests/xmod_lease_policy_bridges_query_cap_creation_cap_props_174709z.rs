//! Cross-module property-based tests for `lease_policy/bridges.rs`, `query_cap.rs`,
//! and `creation_cap.rs` (Run 131 / `174709z`).
//!
//! Covers:
//! - `lease_policy/bridges.rs`: `agent_delegation_scope_digest`,
//!   `verify_leased_agent_delegation`, `session_agreement_scope_digest`,
//!   `verify_leased_session_agreement`, `verify_leased_session_inspection`.
//! - `query_cap.rs`: `QueryCap`, `QueryPathCap`, `serve`, `serve_path`,
//!   `budget_session`, `serve_budgeted`, per-graph frontier isolation,
//!   monotonic attenuation, and strict refusal ordering.
//! - `creation_cap.rs`: `Namespace`, `ObjectKind`, `CreationRights`,
//!   `CreationCap`, `CreationLedger`, `Provenance::digest`, shared per-grant
//!   quota accounting across attenuated caps, and exhaustion journaling.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, Delegation, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding,
};
use id_caps::cap_agreement::{SessionCapInspection, SessionCapabilityAgreement};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant};
use id_caps::creation_cap::{
    AttenuateError as CreationAttenuateError, Attenuation, CreationAct, CreationCap,
    CreationDenial, CreationGrant, CreationLedger, CreationRights, IssueError, MAX_KIND_LEN,
    MAX_NAMESPACE_LEN, NameError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::lease_policy::{
    LeaseCheckContext, LeasePolicyError, LeasePolicyTable, agent_delegation_scope_digest,
    session_agreement_scope_digest, verify_leased_agent_delegation,
    verify_leased_session_agreement, verify_leased_session_inspection,
};
use id_caps::query_cap::{
    AttenuateError as QueryAttenuateError, BudgetedServeError, PathAttenuateError, PathIssueError,
    QueryCap, QueryPathCap, ServeError, budget_session, serve, serve_budgeted, serve_path,
};
use id_caps::world_scopes::WorldScopes;
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::query_budget::{BudgetedError, ExhaustionJournal, QueryBudget};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn test_graph(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn test_record(byte: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn test_assertion(graph_byte: u8, record_byte: u8, val_byte: u8) -> StoredAssertion {
    StoredAssertion {
        record: test_record(record_byte),
        index: 0,
        graph: test_graph(graph_byte),
        triple: Triple::new(
            Term::typed(1, vec![val_byte]),
            Term::typed(2, vec![val_byte.wrapping_add(1)]),
            Term::typed(3, vec![val_byte.wrapping_add(2)]),
        ),
        source_record: None,
    }
}

fn make_var(name: &str) -> Result<Variable, TestCaseError> {
    Variable::new(name).map_err(|err| TestCaseError::fail(format!("variable `{name}`: {err}")))
}

fn make_graph_query(graph_byte: u8, var_name: &str) -> Result<Query, TestCaseError> {
    let v = make_var(var_name)?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(test_graph(graph_byte)),
            subject: Some(TermPattern::Var(v.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![v],
        limit: None,
        cursor: None,
    })
}

fn mint_lease(
    issuer: &SigningKey,
    holder_pk: [u8; 32],
    domain: LeaseDomain,
    granted_ttl_ms: u64,
    renewable: bool,
    max_renew_ttl_ms: u64,
    renewer_delegate_pk: Option<[u8; 32]>,
    scope_digest: [u8; 32],
    epoch: u64,
) -> Result<LeaseToken, TestCaseError> {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "res://xmod-174709z", epoch);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain,
        resource_id: String::from("res://xmod-174709z"),
        scope_id: String::from("scope://xmod-174709z"),
        scope_digest,
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms,
        renewable,
        max_renew_ttl_ms,
        renewer_delegate_pk,
    };
    LeaseToken::sign(grant, issuer)
        .map_err(|err| TestCaseError::fail(format!("mint lease failed: {err}")))
}

fn make_agreement(
    world_id: &str,
    cap_name: &str,
    agreed_at_seq: u64,
    outcome_digest: [u8; 32],
) -> Result<SessionCapabilityAgreement, TestCaseError> {
    let mut granted = BTreeMap::new();
    granted.insert(
        cap_name.to_owned(),
        NarrowedCapGrant {
            cap: cap_name.to_owned(),
            params: BTreeMap::new(),
        },
    );
    let outcome = EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: outcome_digest,
    };
    SessionCapabilityAgreement::from_outcome(
        world_id,
        "sha256:release-174709z",
        "linux-x86_64",
        &outcome,
        Vec::new(),
        None,
        agreed_at_seq,
    )
    .map_err(|err| TestCaseError::fail(format!("from_outcome failed: {err}")))
}

fn make_creation_grant(
    holder: &str,
    ns: &str,
    kinds: &[&str],
    rights: CreationRights,
    quota: u64,
    expires_at: u64,
    nonce: u64,
) -> Result<CreationGrant, TestCaseError> {
    let namespace = Namespace::new(ns)
        .map_err(|err| TestCaseError::fail(format!("namespace `{ns}`: {err}")))?;
    let mut kind_set = BTreeSet::new();
    for k in kinds {
        let parsed =
            ObjectKind::new(k).map_err(|err| TestCaseError::fail(format!("kind `{k}`: {err}")))?;
        kind_set.insert(parsed);
    }
    Ok(CreationGrant {
        holder: holder.to_owned(),
        namespace,
        kinds: kind_set,
        rights,
        quota,
        expires_at,
        nonce,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Suite 1 (`lease_policy/bridges.rs`): Agent delegation lease bridge enforces
    /// scope digest determinism, delegation lifetime ceiling, §9.2 self-delegate
    /// prohibition, and caller-pinned grantor/holder/digest checks.
    #[test]
    fn prop_agent_delegation_lease_bridge_enforces_lifetime_and_self_delegate_guards(
        owner_seed in 1_u8..=80_u8,
        agent_seed in 81_u8..=160_u8,
        relay_seed in 161_u8..=240_u8,
        lifetime_secs in MIN_LIFETIME_SECS..=(MIN_LIFETIME_SECS + 1_200),
        issued_at in 1_000_u64..100_000_u64,
        elapsed_secs in 0_u64..50_u64,
    ) {
        let table = LeasePolicyTable::default_policy();
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let relay = SigningKey::from_bytes(&[relay_seed; 32]);
        let agent_id = AgentId(agent.verifying_key().to_bytes());
        let relay_pk = relay.verifying_key().to_bytes();

        let role = Role::new(
            "bridge-worker",
            WorldScopes::JOIN,
            vec![String::from("world-alpha")],
            MAX_LIFETIME_SECS,
        )
        .map_err(|err| TestCaseError::fail(format!("role: {err:?}")))?;
        let binding = RoleBinding::bind(&owner, "world-alpha", &role, agent_id)
            .map_err(|err| TestCaseError::fail(format!("bind: {err:?}")))?;
        let delegation = Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN,
            issued_at,
            lifetime_secs,
        )
        .map_err(|err| TestCaseError::fail(format!("delegation: {err:?}")))?;

        let digest_a = agent_delegation_scope_digest(&binding, &delegation);
        let digest_b = agent_delegation_scope_digest(&binding, &delegation);
        prop_assert_eq!(digest_a, digest_b);

        let delegation_ms = lifetime_secs.saturating_mul(1_000);
        let valid_ttl_ms = table.capability.min_ttl_ms.min(delegation_ms);
        let fence = LeaseFence::new(1);
        let now_secs = issued_at.saturating_add(elapsed_secs.min(lifetime_secs.saturating_sub(1)));

        // Valid lease within delegation lifetime succeeds.
        let valid_token = mint_lease(
            &owner,
            agent_id.0,
            LeaseDomain::Capability,
            valid_ttl_ms,
            true,
            valid_ttl_ms,
            Some(relay_pk),
            digest_a,
            1,
        )?;
        let win = valid_token
            .anchor_local(5_000)
            .map_err(|err| TestCaseError::fail(format!("anchor: {err}")))?;
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 5_500,
            is_revoked: false,
            expected_grantor: Some(binding.owner),
            expected_holder: Some(binding.agent.0),
            expected_scope_digest: Some(digest_a),
        };
        let verified = verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-alpha",
            now_secs,
            &valid_token,
            &ctx,
        )
        .map_err(|err| TestCaseError::fail(format!("expected valid join: {err}")))?;
        prop_assert_eq!(verified.lease.epoch, 1);

        // Caller-pinned scope digest mismatch fails closed.
        let mut bad_digest = digest_a;
        bad_digest[0] ^= 0xFF;
        let bad_digest_ctx = LeaseCheckContext {
            expected_scope_digest: Some(bad_digest),
            ..ctx
        };
        prop_assert_eq!(
            verify_leased_agent_delegation(
                &table,
                &binding,
                &delegation,
                "world-alpha",
                now_secs,
                &valid_token,
                &bad_digest_ctx,
            ),
            Err(LeasePolicyError::ScopeDigestMismatch)
        );

        // Caller-pinned grantor mismatch fails closed.
        let bad_grantor_ctx = LeaseCheckContext {
            expected_grantor: Some(relay_pk),
            ..ctx
        };
        prop_assert_eq!(
            verify_leased_agent_delegation(
                &table,
                &binding,
                &delegation,
                "world-alpha",
                now_secs,
                &valid_token,
                &bad_grantor_ctx,
            ),
            Err(LeasePolicyError::GrantorMismatch)
        );

        // Self-pinned renewer delegate (§9.2) fails closed.
        let self_delegate_token = mint_lease(
            &owner,
            agent_id.0,
            LeaseDomain::Capability,
            valid_ttl_ms,
            true,
            valid_ttl_ms,
            Some(agent_id.0),
            digest_a,
            1,
        )?;
        let self_win = self_delegate_token
            .anchor_local(5_000)
            .map_err(|err| TestCaseError::fail(format!("self anchor: {err}")))?;
        let self_ctx = LeaseCheckContext {
            window: &self_win,
            expected_grantor: None,
            expected_holder: None,
            expected_scope_digest: None,
            ..ctx
        };
        prop_assert_eq!(
            verify_leased_agent_delegation(
                &table,
                &binding,
                &delegation,
                "world-alpha",
                now_secs,
                &self_delegate_token,
                &self_ctx,
            ),
            Err(LeasePolicyError::DelegateNotAuthorized)
        );

        // Oversized renew ceiling fails closed with LeaseExceedsDelegationLifetime.
        let oversized_ms = delegation_ms.saturating_add(1);
        if oversized_ms <= table.capability.max_ttl_ms {
            let oversized_token = mint_lease(
                &owner,
                agent_id.0,
                LeaseDomain::Capability,
                valid_ttl_ms,
                true,
                oversized_ms,
                Some(relay_pk),
                digest_a,
                1,
            )?;
            let over_win = oversized_token
                .anchor_local(5_000)
                .map_err(|err| TestCaseError::fail(format!("over anchor: {err}")))?;
            let over_ctx = LeaseCheckContext {
                window: &over_win,
                expected_grantor: None,
                expected_holder: None,
                expected_scope_digest: None,
                ..ctx
            };
            prop_assert_eq!(
                verify_leased_agent_delegation(
                    &table,
                    &binding,
                    &delegation,
                    "world-alpha",
                    now_secs,
                    &oversized_token,
                    &over_ctx,
                ),
                Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
                    lease_ttl_ms: oversized_ms,
                    delegation_lifetime_ms: delegation_ms,
                })
            );
        }
    }

    /// Suite 2 (`lease_policy/bridges.rs`): Session capability agreement and live
    /// inspection bridges enforce digest binding, `min_agreed_at_seq`, and ungranted
    /// capability refusal.
    #[test]
    fn prop_session_agreement_and_inspection_lease_bridges_enforce_seq_and_integrity(
        issuer_seed in 1_u8..=120_u8,
        holder_seed in 121_u8..=240_u8,
        agreed_seq in 1_u64..10_000_u64,
        digest_byte in any::<u8>(),
        invocations in 0_u64..500_u64,
    ) {
        let table = LeasePolicyTable::default_policy();
        let issuer = SigningKey::from_bytes(&[issuer_seed; 32]);
        let holder = SigningKey::from_bytes(&[holder_seed; 32]);
        let holder_pk = holder.verifying_key().to_bytes();

        let agreement = make_agreement(
            "world-session-1",
            "net.http_fetch",
            agreed_seq,
            [digest_byte; 32],
        )?;
        let scope_digest = session_agreement_scope_digest(&agreement);
        prop_assert_eq!(scope_digest, session_agreement_scope_digest(&agreement));

        let token = mint_lease(
            &issuer,
            holder_pk,
            LeaseDomain::WorldSession,
            table.world_session.default_ttl_ms,
            false,
            0,
            None,
            scope_digest,
            1,
        )?;
        let win = token
            .anchor_local(1_000)
            .map_err(|err| TestCaseError::fail(format!("anchor: {err}")))?;
        let fence = LeaseFence::new(1);
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 2_000,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: Some(holder_pk),
            expected_scope_digest: Some(scope_digest),
        };

        // Accepting at min_agreed_at_seq == agreed_seq succeeds.
        let bound = verify_leased_session_agreement(
            &table,
            &agreement,
            Some(agreed_seq),
            &token,
            &ctx,
        )
        .map_err(|err| TestCaseError::fail(format!("expected valid session lease: {err}")))?;
        prop_assert_eq!(bound.agreement.agreed_at_seq, agreed_seq);

        // Stale sequence (min_seq > agreed_seq) fails closed.
        let min_seq = agreed_seq.saturating_add(1);
        prop_assert_eq!(
            verify_leased_session_agreement(&table, &agreement, Some(min_seq), &token, &ctx),
            Err(LeasePolicyError::StaleSessionAgreementSeq {
                agreed_at_seq: agreed_seq,
                min_agreed_at_seq: min_seq,
            })
        );

        // Live inspection with only granted capabilities succeeds.
        let mut counts = BTreeMap::new();
        counts.insert(String::from("net.http_fetch"), invocations);
        let valid_inspection = SessionCapInspection {
            agreement: agreement.clone(),
            invocation_counts: counts,
        };
        let verified = verify_leased_session_inspection(
            &table,
            &valid_inspection,
            Some(agreed_seq),
            &token,
            &ctx,
        )
        .map_err(|err| TestCaseError::fail(format!("valid inspection failed: {err}")))?;
        prop_assert_eq!(verified.epoch, 1);

        // Live inspection containing an ungranted capability fails closed.
        let mut bad_counts = BTreeMap::new();
        bad_counts.insert(String::from("fs.write_root"), 1);
        let bad_inspection = SessionCapInspection {
            agreement,
            invocation_counts: bad_counts,
        };
        let bad_res = verify_leased_session_inspection(
            &table,
            &bad_inspection,
            Some(agreed_seq),
            &token,
            &ctx,
        );
        prop_assert!(matches!(
            bad_res,
            Err(LeasePolicyError::InvalidSessionInspection(_))
        ));
    }

    /// Suite 3 (`query_cap.rs`): `QueryCap` enforces strict expiry boundary,
    /// monotonic attenuation, and field-sensitive deterministic `id()`.
    #[test]
    fn prop_query_cap_expiry_attenuation_and_id_sensitivity(
        graph_byte in 1_u8..=200_u8,
        frontier_byte in any::<u8>(),
        expires_at in 10_u64..100_000_u64,
        narrow_delta in 0_u64..10_u64,
        widen_delta in 1_u64..10_000_u64,
    ) {
        let query = make_graph_query(graph_byte, "s")?;
        let frontier = Frontier([frontier_byte; 32]);
        let cap = QueryCap::issue(test_graph(graph_byte), &query, frontier, expires_at);

        prop_assert!(!cap.is_expired(expires_at.saturating_sub(1)));
        prop_assert!(cap.is_expired(expires_at));
        prop_assert!(cap.is_expired(expires_at.saturating_add(1)));

        let earlier = expires_at.saturating_sub(narrow_delta);
        let attenuated = cap
            .attenuate(earlier)
            .map_err(|err| TestCaseError::fail(format!("attenuate failed: {err}")))?;
        prop_assert_eq!(attenuated.graph, cap.graph);
        prop_assert_eq!(attenuated.query_digest, cap.query_digest);
        prop_assert_eq!(attenuated.frontier_pin, cap.frontier_pin);
        prop_assert_eq!(attenuated.expires_at, earlier);

        if earlier < expires_at {
            prop_assert_ne!(attenuated.id(), cap.id());
        } else {
            prop_assert_eq!(attenuated.id(), cap.id());
        }

        let later = expires_at.saturating_add(widen_delta);
        prop_assert_eq!(
            cap.attenuate(later),
            Err(QueryAttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: later,
            })
        );
    }

    /// Suite 4 (`query_cap.rs`): `serve` enforces per-graph frontier isolation
    /// and strict refusal ordering (`Expired` -> `DigestMismatch` -> `FrontierMismatch`).
    #[test]
    fn prop_query_cap_serve_order_and_cross_graph_frontier_isolation(
        g_primary in 1_u8..=100_u8,
        g_other in 101_u8..=200_u8,
        val_a in 1_u8..=100_u8,
        val_b in 101_u8..=200_u8,
        expires_at in 50_u64..10_000_u64,
    ) {
        let snap_v1 = Snapshot::new(vec![
            test_assertion(g_primary, 1, val_a),
            test_assertion(g_other, 2, val_a),
        ]);
        let query_primary = make_graph_query(g_primary, "s")?;
        let query_other = make_graph_query(g_other, "s")?;
        let cap = QueryCap::issue_for_snapshot(
            test_graph(g_primary),
            &query_primary,
            &snap_v1,
            expires_at,
        );

        let now = expires_at.saturating_sub(1);
        let page_v1 = serve(&cap, &query_primary, &snap_v1, &Profile::INITIAL, now)
            .map_err(|err| TestCaseError::fail(format!("serve v1 failed: {err}")))?;
        prop_assert_eq!(page_v1.rows.len(), 1);
        prop_assert!(page_v1.complete);

        // Mutating an unrelated graph must NOT invalidate `cap`.
        let snap_other_mutated = Snapshot::new(vec![
            test_assertion(g_primary, 1, val_a),
            test_assertion(g_other, 2, val_a),
            test_assertion(g_other, 3, val_b),
        ]);
        let page_isolated = serve(
            &cap,
            &query_primary,
            &snap_other_mutated,
            &Profile::INITIAL,
            now,
        )
        .map_err(|err| TestCaseError::fail(format!("cross-graph isolation broken: {err}")))?;
        prop_assert_eq!(page_isolated.rows.len(), 1);

        // Mutating the cap's own graph triggers FrontierMismatch.
        let snap_primary_mutated = Snapshot::new(vec![
            test_assertion(g_primary, 1, val_a),
            test_assertion(g_primary, 4, val_b),
        ]);
        prop_assert_eq!(
            serve(
                &cap,
                &query_primary,
                &snap_primary_mutated,
                &Profile::INITIAL,
                now,
            ),
            Err(ServeError::FrontierMismatch)
        );

        // Strict refusal order: Expired beats DigestMismatch and FrontierMismatch.
        prop_assert_eq!(
            serve(
                &cap,
                &query_other,
                &snap_primary_mutated,
                &Profile::INITIAL,
                expires_at,
            ),
            Err(ServeError::Expired)
        );
        // DigestMismatch beats FrontierMismatch when unexpired.
        prop_assert_eq!(
            serve(
                &cap,
                &query_other,
                &snap_primary_mutated,
                &Profile::INITIAL,
                now,
            ),
            Err(ServeError::DigestMismatch)
        );
    }

    /// Suite 5 (`query_cap.rs`): `QueryPathCap` rejects empty issuance/subsets,
    /// rejects digest widening and later expiry, and serves only kept queries.
    #[test]
    fn prop_query_path_cap_issuance_attenuation_and_serve_path(
        g_byte in 1_u8..=150_u8,
        val_byte in 1_u8..=200_u8,
        expires_at in 20_u64..10_000_u64,
    ) {
        let snap = Snapshot::new(vec![test_assertion(g_byte, 1, val_byte)]);
        let q1 = make_graph_query(g_byte, "s")?;
        let q2 = make_graph_query(g_byte, "x")?;
        let q_foreign = make_graph_query(g_byte.saturating_add(1), "z")?;

        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(test_graph(g_byte), &[], &snap, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        let path_cap = QueryPathCap::issue_for_snapshot(
            test_graph(g_byte),
            &[q1.clone(), q2.clone()],
            &snap,
            expires_at,
        )
        .map_err(|err| TestCaseError::fail(format!("issue path cap: {err}")))?;
        prop_assert!(path_cap.names(&q1));
        prop_assert!(path_cap.names(&q2));
        prop_assert!(!path_cap.names(&q_foreign));

        // from_cap produces a single-element path cap matching QueryCap.
        let single_cap = QueryCap::issue_for_snapshot(test_graph(g_byte), &q1, &snap, expires_at);
        let from_single = QueryPathCap::from_cap(&single_cap);
        prop_assert_eq!(from_single.query_digests.len(), 1);
        prop_assert!(from_single.names(&q1));

        // Attenuation rejects empty subset, foreign digest, and later expiry.
        prop_assert_eq!(
            path_cap.attenuate(&[], expires_at),
            Err(PathAttenuateError::EmptySubset)
        );
        prop_assert_eq!(
            path_cap.attenuate(&[q_foreign.digest()], expires_at),
            Err(PathAttenuateError::NotInSet {
                digest: q_foreign.digest(),
            })
        );
        prop_assert_eq!(
            path_cap.attenuate(&[q1.digest()], expires_at.saturating_add(1)),
            Err(PathAttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: expires_at.saturating_add(1),
            })
        );

        // Narrowing to [q1] serves q1 and refuses q2 with DigestNotInSet.
        let narrowed = path_cap
            .attenuate(&[q1.digest()], expires_at.saturating_sub(1))
            .map_err(|err| TestCaseError::fail(format!("narrow path cap: {err}")))?;
        let now = expires_at.saturating_sub(2);
        let page = serve_path(&narrowed, &q1, &snap, &Profile::INITIAL, now)
            .map_err(|err| TestCaseError::fail(format!("serve_path q1: {err}")))?;
        prop_assert_eq!(page.rows.len(), 1);
        prop_assert_eq!(
            serve_path(&narrowed, &q2, &snap, &Profile::INITIAL, now),
            Err(ServeError::DigestNotInSet)
        );
    }

    /// Suite 6 (`query_cap.rs`): `serve_budgeted` refuses cap errors before touching
    /// the budget or exhaustion journal, then journals exhaustion once `max_pages` is hit.
    #[test]
    fn prop_query_cap_budgeted_serve_refusals_precede_charging_and_exhaustion_journals(
        g_byte in 1_u8..=150_u8,
        val_byte in 1_u8..=200_u8,
        max_pages in 1_u32..=3_u32,
        expires_at in 50_u64..10_000_u64,
    ) {
        let snap = Snapshot::new(vec![test_assertion(g_byte, 1, val_byte)]);
        let query = make_graph_query(g_byte, "s")?;
        let cap = QueryCap::issue_for_snapshot(test_graph(g_byte), &query, &snap, expires_at);
        let budget = QueryBudget {
            max_scanned: 1_000,
            max_rows: 100,
            max_pages,
            max_elapsed_ms: 1_000,
        };
        let mut session = budget_session(&cap, budget);
        let mut journal = ExhaustionJournal::new();
        let mut clock = || 0_u64;

        // Expired cap refusal must NOT consume any budget or journal exhaustion.
        let exp_res = serve_budgeted(
            &cap,
            &query,
            &snap,
            &Profile::INITIAL,
            expires_at,
            &mut session,
            &mut clock,
            &mut journal,
        );
        prop_assert_eq!(exp_res, Err(BudgetedServeError::Cap(ServeError::Expired)));
        prop_assert_eq!(journal.records().count(), 0);

        // Consume all `max_pages` pages validly.
        let now = expires_at.saturating_sub(1);
        for _ in 0..max_pages {
            let page = serve_budgeted(
                &cap,
                &query,
                &snap,
                &Profile::INITIAL,
                now,
                &mut session,
                &mut clock,
                &mut journal,
            )
            .map_err(|err| TestCaseError::fail(format!("expected budgeted page: {err}")))?;
            prop_assert_eq!(page.rows.len(), 1);
        }

        // Next read exhausts the budget and journals a record for `cap.id()`.
        let next = serve_budgeted(
            &cap,
            &query,
            &snap,
            &Profile::INITIAL,
            now,
            &mut session,
            &mut clock,
            &mut journal,
        );
        prop_assert!(matches!(
            next,
            Err(BudgetedServeError::Budget(BudgetedError::Exhausted(_)))
        ));
        prop_assert!(journal.records().count() > 0);
    }

    /// Suite 7 (`creation_cap.rs`): `Namespace`, `ObjectKind`, `CreationRights`,
    /// and `CreationCap::issue` validate bounds, charsets, bitmasks, and nonce sensitivity.
    #[test]
    fn prop_creation_cap_names_rights_and_issue_validation(
        raw_bits in any::<u8>(),
        nonce_a in any::<u64>(),
        nonce_b in any::<u64>(),
        quota in 0_u64..1_000_u64,
        expires_at in 10_u64..100_000_u64,
    ) {
        // CreationRights bitmask accepts only 0..=3.
        match CreationRights::from_bits(raw_bits) {
            Some(r) => {
                prop_assert!(raw_bits <= 0b11);
                prop_assert_eq!(r.bits(), raw_bits);
            }
            None => {
                prop_assert!(raw_bits > 0b11);
            }
        }

        // Namespace validation: empty, empty segment, and over-length rejected.
        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        prop_assert_eq!(Namespace::new("notes//public"), Err(NameError::EmptySegment));
        prop_assert_eq!(Namespace::new("/leading"), Err(NameError::EmptySegment));
        let over_ns = "a".repeat(MAX_NAMESPACE_LEN + 1);
        prop_assert_eq!(
            Namespace::new(&over_ns),
            Err(NameError::TooLong {
                len: MAX_NAMESPACE_LEN + 1,
                max: MAX_NAMESPACE_LEN,
            })
        );

        // ObjectKind validation: uppercase rejected, over-length rejected.
        prop_assert_eq!(ObjectKind::new("Note"), Err(NameError::BadChar('N')));
        let over_kind = "k".repeat(MAX_KIND_LEN + 1);
        prop_assert_eq!(
            ObjectKind::new(&over_kind),
            Err(NameError::TooLong {
                len: MAX_KIND_LEN + 1,
                max: MAX_KIND_LEN,
            })
        );

        // Issue validation rejects empty holder, empty kinds, and NONE rights.
        let ns = Namespace::new("curators/alpha")
            .map_err(|err| TestCaseError::fail(format!("ns: {err}")))?;
        let kind = ObjectKind::new("note-item")
            .map_err(|err| TestCaseError::fail(format!("kind: {err}")))?;
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::new(),
                namespace: ns.clone(),
                kinds: BTreeSet::from([kind.clone()]),
                rights: CreationRights::OBJECTS,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::EmptyHolder)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::from("app.curator"),
                namespace: ns.clone(),
                kinds: BTreeSet::new(),
                rights: CreationRights::OBJECTS,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::NoKinds)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::from("app.curator"),
                namespace: ns,
                kinds: BTreeSet::from([kind]),
                rights: CreationRights::NONE,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::NoRights)
        );

        // Distinct nonces produce distinct GrantIds.
        let g_a = make_creation_grant(
            "app.curator",
            "curators/alpha",
            &["note-item"],
            CreationRights::ALL,
            quota,
            expires_at,
            nonce_a,
        )?;
        let g_b = make_creation_grant(
            "app.curator",
            "curators/alpha",
            &["note-item"],
            CreationRights::ALL,
            quota,
            expires_at,
            nonce_b,
        )?;
        let cap_a = CreationCap::issue(g_a)
            .map_err(|err| TestCaseError::fail(format!("issue a: {err}")))?;
        let cap_b = CreationCap::issue(g_b)
            .map_err(|err| TestCaseError::fail(format!("issue b: {err}")))?;
        if nonce_a == nonce_b {
            prop_assert_eq!(cap_a.grant, cap_b.grant);
        } else {
            prop_assert_ne!(cap_a.grant, cap_b.grant);
        }
    }

    /// Suite 8 (`creation_cap.rs`): `CreationCap::attenuate` strictly narrows and
    /// `CreationLedger::authorize` shares per-grant quota across parent and attenuated
    /// copies while journaling only the first `QuotaExhausted` per grant.
    #[test]
    fn prop_creation_cap_attenuation_and_shared_grant_quota_ledger(
        parent_quota in 2_u64..=6_u64,
        expires_at in 50_u64..10_000_u64,
        nonce in any::<u64>(),
    ) {
        let grant = make_creation_grant(
            "app.viewer",
            "library/shared",
            &["bookmark", "citation"],
            CreationRights::ALL,
            parent_quota,
            expires_at,
            nonce,
        )?;
        let parent = CreationCap::issue(grant)
            .map_err(|err| TestCaseError::fail(format!("issue parent: {err}")))?;

        let bookmark = ObjectKind::new("bookmark")
            .map_err(|err| TestCaseError::fail(format!("kind: {err}")))?;
        let alien_kind = ObjectKind::new("alien")
            .map_err(|err| TestCaseError::fail(format!("alien: {err}")))?;

        // Widening / vacuous attenuation attempts all fail closed.
        prop_assert_eq!(
            parent.attenuate(&Attenuation {
                kinds: Some(BTreeSet::new()),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::NoKinds)
        );
        prop_assert_eq!(
            parent.attenuate(&Attenuation {
                kinds: Some(BTreeSet::from([alien_kind.clone()])),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::KindNotHeld(alien_kind))
        );
        prop_assert_eq!(
            parent.attenuate(&Attenuation {
                rights: Some(CreationRights::NONE),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::NoRights)
        );
        prop_assert_eq!(
            parent.attenuate(&Attenuation {
                quota: Some(parent_quota.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::LargerQuota {
                held: parent_quota,
                requested: parent_quota.saturating_add(1),
            })
        );
        prop_assert_eq!(
            parent.attenuate(&Attenuation {
                expires_at: Some(expires_at.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::LaterExpiry {
                held: expires_at,
                requested: expires_at.saturating_add(1),
            })
        );

        // Valid attenuation preserves grant, holder, and namespace.
        let child_quota = parent_quota.saturating_sub(1);
        let child = parent
            .attenuate(&Attenuation {
                kinds: Some(BTreeSet::from([bookmark.clone()])),
                rights: Some(CreationRights::OBJECTS),
                quota: Some(child_quota),
                expires_at: Some(expires_at.saturating_sub(1)),
            })
            .map_err(|err| TestCaseError::fail(format!("attenuate child: {err}")))?;
        prop_assert_eq!(child.grant, parent.grant);
        prop_assert_eq!(&child.holder, &parent.holder);
        prop_assert_eq!(&child.namespace, &parent.namespace);

        // Child cannot widen back to LINKS.
        prop_assert_eq!(
            child.attenuate(&Attenuation {
                rights: Some(CreationRights::LINKS),
                ..Attenuation::default()
            }),
            Err(CreationAttenuateError::RightsNotHeld {
                held: CreationRights::OBJECTS,
                requested: CreationRights::LINKS,
            })
        );

        // Shared quota ledger accounting across parent and child.
        let mut ledger = CreationLedger::new();
        let req_obj = id_caps::creation_cap::CreationRequest {
            namespace: parent.namespace.clone(),
            kind: bookmark,
            act: CreationAct::Object,
            source: SourceEvent::Fetch {
                url: String::from("https://example.org/doc"),
                capture: [7_u8; 32],
            },
        };
        let now = expires_at.saturating_sub(2);
        let prov1 = ledger
            .authorize(&child, &req_obj, now)
            .map_err(|err| TestCaseError::fail(format!("child auth 1: {err}")))?;
        prop_assert_eq!(prov1.sequence, 1);
        prop_assert_eq!(ledger.used(&parent.grant), 1);

        // Consume remaining parent quota; digests must differ by sequence.
        let mut prev_digest = prov1.digest();
        for expected_seq in 2..=parent_quota {
            let prov = ledger
                .authorize(&parent, &req_obj, now)
                .map_err(|err| TestCaseError::fail(format!("parent auth {expected_seq}: {err}")))?;
            prop_assert_eq!(prov.sequence, expected_seq);
            let d = prov.digest();
            prop_assert_ne!(d, prev_digest);
            prev_digest = d;
        }

        // Next two attempts hit QuotaExhausted, but journal records only the FIRST event per grant.
        let deny1 = ledger.authorize(&parent, &req_obj, now);
        let deny2 = ledger.authorize(&parent, &req_obj, now);
        prop_assert!(matches!(deny1, Err(CreationDenial::QuotaExhausted(_))));
        prop_assert!(matches!(deny2, Err(CreationDenial::QuotaExhausted(_))));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
        prop_assert_eq!(ledger.used(&parent.grant), parent_quota);
    }

    /// Suite 9 (Cross-module bridge): Shared expiry boundary and state isolation
    /// across `lease_policy/bridges.rs`, `query_cap.rs`, and `creation_cap.rs`.
    #[test]
    fn prop_xmod_leased_session_query_and_creation_cap_shared_expiry_and_isolation(
        issuer_seed in 1_u8..=100_u8,
        holder_seed in 101_u8..=200_u8,
        g_byte in 1_u8..=100_u8,
        expires_at in 100_u64..10_000_u64,
        nonce in any::<u64>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let issuer = SigningKey::from_bytes(&[issuer_seed; 32]);
        let holder = SigningKey::from_bytes(&[holder_seed; 32]);
        let holder_pk = holder.verifying_key().to_bytes();

        // 1. Leased SessionCapabilityAgreement
        let agreement = make_agreement("world-xmod", "graph.query", 10, [42_u8; 32])?;
        let scope_digest = session_agreement_scope_digest(&agreement);
        let ttl_ms = table.world_session.default_ttl_ms;
        let lease_token = mint_lease(
            &issuer,
            holder_pk,
            LeaseDomain::WorldSession,
            ttl_ms,
            false,
            0,
            None,
            scope_digest,
            1,
        )?;
        let win = lease_token
            .anchor_local(1_000)
            .map_err(|err| TestCaseError::fail(format!("anchor: {err}")))?;
        let fence = LeaseFence::new(1);
        let active_ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 1_500,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: Some(holder_pk),
            expected_scope_digest: Some(scope_digest),
        };

        // 2. QueryCap
        let snap = Snapshot::new(vec![test_assertion(g_byte, 1, 9)]);
        let query = make_graph_query(g_byte, "s")?;
        let qcap = QueryCap::issue_for_snapshot(test_graph(g_byte), &query, &snap, expires_at);

        // 3. CreationCap + CreationLedger
        let cgrant = make_creation_grant(
            "app.xmod",
            "xmod/ns",
            &["note"],
            CreationRights::OBJECTS,
            2,
            expires_at,
            nonce,
        )?;
        let ccap = CreationCap::issue(cgrant)
            .map_err(|err| TestCaseError::fail(format!("issue ccap: {err}")))?;
        let creq = id_caps::creation_cap::CreationRequest {
            namespace: ccap.namespace.clone(),
            kind: ObjectKind::new("note")
                .map_err(|err| TestCaseError::fail(format!("kind: {err}")))?,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: String::from("irc"),
                message_id: String::from("msg-174709z"),
            },
        };
        let mut ledger = CreationLedger::new();

        // Active window: all three succeed.
        let now_active = expires_at.saturating_sub(1);
        prop_assert!(
            verify_leased_session_agreement(&table, &agreement, Some(10), &lease_token, &active_ctx)
                .is_ok()
        );
        prop_assert!(serve(&qcap, &query, &snap, &Profile::INITIAL, now_active).is_ok());
        prop_assert!(ledger.authorize(&ccap, &creq, now_active).is_ok());
        prop_assert_eq!(ledger.used(&ccap.grant), 1);

        // Expired boundary: all three fail closed and CreationLedger count stays unchanged.
        let expired_ctx = LeaseCheckContext {
            now_mono_ms: 1_000_u64.saturating_add(ttl_ms),
            ..active_ctx
        };
        prop_assert!(matches!(
            verify_leased_session_agreement(
                &table,
                &agreement,
                Some(10),
                &lease_token,
                &expired_ctx,
            ),
            Err(LeasePolicyError::LeaseExpired { .. })
        ), "expected LeaseExpired");
        prop_assert_eq!(
            serve(&qcap, &query, &snap, &Profile::INITIAL, expires_at),
            Err(ServeError::Expired)
        );
        prop_assert_eq!(
            ledger.authorize(&ccap, &creq, expires_at),
            Err(CreationDenial::Expired {
                expires_at,
                now: expires_at,
            })
        );
        prop_assert_eq!(ledger.used(&ccap.grant), 1);
    }
}
