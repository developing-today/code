//! Defensive offline-replay and adversarial boundary tests for
//! [`id_sync::federation::slices::b18_query_privacy`].
//!
//! Covers fail-closed policy validation (all `PolicyError` variants and
//! decision-truthfulness invariants), default-local-only opt-in enforcement,
//! recipient allowlisting, retention ceiling and `u64::MAX` clamping, and
//! transport `Gate` rejection of unreleased peers, tampered disclosures, and
//! expired replays (Refs #10264, Refs #9144).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OriginKey, PeerKey, RequestId};

const ORIGIN: OriginKey = [0x0A; 32];
const PEER_A: PeerKey = [0x1A; 32];
const PEER_B: PeerKey = [0x2B; 32];
const PEER_C: PeerKey = [0x3C; 32];
const REQ_1: RequestId = RequestId([0x4D; 32]);

fn sample_query(scope: &[u8], expires_at: u64) -> Query {
    Query {
        request_id: REQ_1,
        origin: ORIGIN,
        scope: scope.to_vec(),
        terms: b"offline-replay-audit".to_vec(),
        limit: Some(25),
        expires_at,
    }
}

#[test]
fn policy_construction_rejects_every_misconfiguration_and_truthfulness_lie() {
    let scope = b"shared/audit".to_vec();

    // 1. No recipients.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::new(),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: 60,
            relay: false,
            decision: Decision::Accepted,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::NoRecipients {
            scope: scope.clone()
        })
    );

    // 2. Missing required field: Terms.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Scope, Field::Limit]),
            retention_secs: 60,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::MissingRequired {
            scope: scope.clone(),
            field: Field::Terms,
        })
    );

    // 3. Missing required field: Scope.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Limit]),
            retention_secs: 60,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::MissingRequired {
            scope: scope.clone(),
            field: Field::Scope,
        })
    );

    // 4. Zero retention.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: 0,
            relay: false,
            decision: Decision::Accepted,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::ZeroRetention {
            scope: scope.clone(),
        })
    );

    // 5. Retention above ceiling (MAX_RETENTION_SECS + 1 rejected; exact ceiling accepted).
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: MAX_RETENTION_SECS + 1,
            relay: false,
            decision: Decision::Accepted,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::RetentionAboveCeiling {
            scope: scope.clone(),
        })
    );

    let ok_at_ceiling = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: MAX_RETENTION_SECS,
            relay: true,
            decision: Decision::Accepted,
        }),
    )]));
    assert!(ok_at_ceiling.is_ok());

    // 6. Relay enabled while Origin withheld.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Scope, Field::Limit, Field::Deadline]),
            retention_secs: 60,
            relay: true,
            decision: Decision::Mitigated,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::RelayNeedsOrigin {
            scope: scope.clone(),
        })
    );

    // 7. Decision mismatch: Accepted while withholding an optional field.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Scope]),
            retention_secs: 60,
            relay: false,
            decision: Decision::Accepted,
        }),
    )]));
    assert_eq!(
        err,
        Err(PolicyError::DecisionMismatch {
            scope: scope.clone(),
        })
    );

    // 8. Decision mismatch: Mitigated while disclosing all five fields.
    let err = PrivacyPolicy::new(BTreeMap::from([(
        scope.clone(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: 60,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]));
    assert_eq!(err, Err(PolicyError::DecisionMismatch { scope }));
}

#[test]
fn unconfigured_and_local_only_scopes_fail_closed_and_dedup_candidates() -> Result<(), String> {
    let policy = PrivacyPolicy::new(BTreeMap::from([(
        b"private/local".to_vec(),
        ScopePolicy::LocalOnly,
    )]))
    .map_err(|err| format!("policy build failed: {err:?}"))?;

    assert_eq!(policy.len(), 1);
    assert!(!policy.is_empty());
    let snap = policy.snapshot();
    assert_eq!(snap.configured_scopes, 1);
    assert_eq!(snap.local_only_scopes, 1);
    assert_eq!(snap.disclosing_scopes, 0);
    assert_eq!(snap.max_retention_secs, None);

    // Duplicate candidates are deduplicated; unconfigured scope withholds everyone.
    let unconfigured_q = sample_query(b"unlisted/scope", 5_000);
    let rel_unconf = release(&policy, &unconfigured_q, &[PEER_A, PEER_A, PEER_B], 1_000)
        .map_err(|err| format!("release failed: {err:?}"))?;
    assert!(rel_unconf.sends.is_empty());
    assert!(rel_unconf.recipients().is_empty());
    assert_eq!(rel_unconf.decision, None);
    assert_eq!(
        rel_unconf.withheld.get(&PEER_A),
        Some(&Withheld::Unconfigured)
    );
    assert_eq!(
        rel_unconf.withheld.get(&PEER_B),
        Some(&Withheld::Unconfigured)
    );
    let summary_unconf = rel_unconf.summary();
    assert_eq!(summary_unconf.released_count, 0);
    assert_eq!(summary_unconf.withheld_count, 2);
    assert_eq!(summary_unconf.withheld_unconfigured, 2);

    // Explicit LocalOnly scope withholds everyone with Withheld::LocalOnly.
    let local_q = sample_query(b"private/local", 5_000);
    let rel_local = release(&policy, &local_q, &[PEER_A, PEER_B], 1_000)
        .map_err(|err| format!("local release failed: {err:?}"))?;
    assert!(rel_local.sends.is_empty());
    assert_eq!(rel_local.decision, None);
    let summary_local = rel_local.summary();
    assert_eq!(summary_local.withheld_local_only, 2);
    assert_eq!(summary_local.withheld_unconfigured, 0);
    Ok(())
}

#[test]
fn release_enforces_allowlist_field_minimization_retention_clamping_and_expiry()
-> Result<(), String> {
    let policy = PrivacyPolicy::new(BTreeMap::from([(
        b"mitigated/scope".to_vec(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Scope, Field::Limit]),
            retention_secs: 3_600,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]))
    .map_err(|err| format!("policy build failed: {err:?}"))?;

    // Expired at exact boundary (now == expires_at) and past expiry.
    let q = sample_query(b"mitigated/scope", 2_000);
    assert_eq!(
        release(&policy, &q, &[PEER_A], 2_000),
        Err(ReleaseError::Expired)
    );
    assert_eq!(
        release(&policy, &q, &[PEER_A], 2_001),
        Err(ReleaseError::Expired)
    );

    // Retention exceeds query.expires_at, so retain_until clamps to query.expires_at (2_000).
    let rel = release(&policy, &q, &[PEER_A, PEER_B], 1_500)
        .map_err(|err| format!("release failed: {err:?}"))?;
    assert_eq!(rel.decision, Some(Decision::Mitigated));
    assert_eq!(rel.recipients(), BTreeSet::from([PEER_A]));
    assert_eq!(rel.withheld.get(&PEER_B), Some(&Withheld::NotAuthorized));
    let summary = rel.summary();
    assert_eq!(summary.released_count, 1);
    assert_eq!(summary.withheld_not_authorized, 1);

    let disc = rel
        .sends
        .get(&PEER_A)
        .ok_or_else(|| "missing PEER_A disclosure".to_string())?;
    assert_eq!(disc.limit, Some(25));
    assert_eq!(disc.deadline, None);
    assert_eq!(disc.origin, None);
    assert_eq!(disc.retain_until, 2_000);
    assert!(!disc.relay);
    assert_eq!(
        disc.fields(),
        BTreeSet::from([Field::Terms, Field::Scope, Field::Limit])
    );

    // Near-u64::MAX release saturates without integer overflow.
    let near_max_q = sample_query(b"mitigated/scope", u64::MAX);
    let rel_max = release(&policy, &near_max_q, &[PEER_A], u64::MAX - 5)
        .map_err(|err| format!("near-max release failed: {err:?}"))?;
    let disc_max = rel_max
        .sends
        .get(&PEER_A)
        .ok_or_else(|| "missing near-max disclosure".to_string())?;
    assert_eq!(disc_max.retain_until, u64::MAX);
    Ok(())
}

#[test]
fn gate_rejects_unreleased_peer_tampered_disclosure_and_expired_replay_without_recording()
-> Result<(), String> {
    let policy = PrivacyPolicy::new(BTreeMap::from([(
        b"mitigated/scope".to_vec(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Scope]),
            retention_secs: 120,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]))
    .map_err(|err| format!("policy build failed: {err:?}"))?;

    let q = sample_query(b"mitigated/scope", 5_000);
    let rel = release(&policy, &q, &[PEER_A, PEER_B], 1_000)
        .map_err(|err| format!("release failed: {err:?}"))?;
    let disc = rel
        .sends
        .get(&PEER_A)
        .ok_or_else(|| "missing PEER_A disclosure".to_string())?
        .clone();

    let mut gate = Gate::new();
    gate.admit(&rel);
    assert_eq!(gate.held(), 1);

    // Withheld peer cannot receive PEER_A's disclosure.
    assert_eq!(gate.send(PEER_B, &disc, 1_100), Err(GateError::NotReleased));

    // Expired send at exact expiry boundary is rejected before mismatch check.
    assert_eq!(gate.send(PEER_A, &disc, 5_000), Err(GateError::Expired));

    // Every single field-tampering vector is rejected with GateError::Mismatch.
    let mut tampered_relay = disc.clone();
    tampered_relay.relay = true;
    assert_eq!(
        gate.send(PEER_A, &tampered_relay, 1_100),
        Err(GateError::Mismatch)
    );

    let mut tampered_retain = disc.clone();
    tampered_retain.retain_until = disc.retain_until + 1;
    assert_eq!(
        gate.send(PEER_A, &tampered_retain, 1_100),
        Err(GateError::Mismatch)
    );

    let mut tampered_origin = disc.clone();
    tampered_origin.origin = Some(ORIGIN);
    assert_eq!(
        gate.send(PEER_A, &tampered_origin, 1_100),
        Err(GateError::Mismatch)
    );

    let mut tampered_deadline = disc.clone();
    tampered_deadline.deadline = Some(5_000);
    assert_eq!(
        gate.send(PEER_A, &tampered_deadline, 1_100),
        Err(GateError::Mismatch)
    );

    let mut tampered_limit = disc.clone();
    tampered_limit.limit = Some(25);
    assert_eq!(
        gate.send(PEER_A, &tampered_limit, 1_100),
        Err(GateError::Mismatch)
    );

    let mut tampered_terms = disc.clone();
    tampered_terms.terms = b"exfiltrated-terms".to_vec();
    assert_eq!(
        gate.send(PEER_A, &tampered_terms, 1_100),
        Err(GateError::Mismatch)
    );

    // Zero sends recorded on refusal.
    assert!(gate.sent().is_empty());
    Ok(())
}

#[test]
fn gate_replacement_prune_lifecycle_and_observability_snapshots() -> Result<(), String> {
    let broad_policy = PrivacyPolicy::new(BTreeMap::from([(
        b"shared/scope".to_vec(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A, PEER_C]),
            fields: Field::ALL.into_iter().collect(),
            retention_secs: 600,
            relay: true,
            decision: Decision::Accepted,
        }),
    )]))
    .map_err(|err| format!("broad policy failed: {err:?}"))?;

    let narrow_policy = PrivacyPolicy::new(BTreeMap::from([(
        b"shared/scope".to_vec(),
        ScopePolicy::Disclose(Disclose {
            recipients: BTreeSet::from([PEER_A]),
            fields: BTreeSet::from([Field::Terms, Field::Scope]),
            retention_secs: 300,
            relay: false,
            decision: Decision::Mitigated,
        }),
    )]))
    .map_err(|err| format!("narrow policy failed: {err:?}"))?;

    let q = sample_query(b"shared/scope", 4_000);
    let broad_rel = release(&broad_policy, &q, &[PEER_A, PEER_C], 1_000)
        .map_err(|err| format!("broad release failed: {err:?}"))?;
    let broad_disc_a = broad_rel
        .sends
        .get(&PEER_A)
        .ok_or_else(|| "missing broad PEER_A disclosure".to_string())?
        .clone();
    let broad_disc_c = broad_rel
        .sends
        .get(&PEER_C)
        .ok_or_else(|| "missing broad PEER_C disclosure".to_string())?
        .clone();

    let mut gate = Gate::new();
    gate.admit(&broad_rel);
    assert_eq!(gate.held(), 2);

    // Re-admitting a narrowed release for (REQ_1, PEER_A) supersedes the broader one.
    let narrow_rel = release(&narrow_policy, &q, &[PEER_A], 1_000)
        .map_err(|err| format!("narrow release failed: {err:?}"))?;
    let narrow_disc_a = narrow_rel
        .sends
        .get(&PEER_A)
        .ok_or_else(|| "missing narrow PEER_A disclosure".to_string())?
        .clone();
    gate.admit(&narrow_rel);

    // Replaying the superseded broad disclosure for PEER_A fails with Mismatch.
    assert_eq!(
        gate.send(PEER_A, &broad_disc_a, 1_200),
        Err(GateError::Mismatch)
    );
    assert_eq!(gate.send(PEER_A, &narrow_disc_a, 1_200), Ok(()));
    assert_eq!(gate.send(PEER_C, &broad_disc_c, 1_200), Ok(()));

    let snap_active = gate.snapshot_at(1_500);
    assert_eq!(snap_active.held_releases, 2);
    assert_eq!(snap_active.active_releases_at, 2);
    assert_eq!(snap_active.expired_releases_at, 0);
    assert_eq!(snap_active.total_sent, 2);
    assert_eq!(snap_active.distinct_recipients_sent, 2);

    // At expiry, snapshot reports expired releases and prune removes them while keeping send log.
    let snap_expired = gate.snapshot_at(4_000);
    assert_eq!(snap_expired.active_releases_at, 0);
    assert_eq!(snap_expired.expired_releases_at, 2);

    gate.prune(4_000);
    assert_eq!(gate.held(), 0);
    assert_eq!(gate.sent().len(), 2);
    assert_eq!(
        gate.send(PEER_A, &narrow_disc_a, 3_999),
        Err(GateError::NotReleased)
    );
    Ok(())
}
