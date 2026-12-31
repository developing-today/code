//! Defensive offline-replay verification tests for `id_core::residency`.
//!
//! Covers fail-closed evaluation precedence, untrusted-issuer verifier
//! isolation, clock-skew and `u64` expiry boundaries, multi-hop same-plane
//! compromise detection, serial-bound revocation, subject isolation,
//! assurance-bar layering, and transport-hop narrowing.
//!
//! Refs #3398, #5529, #5683, #7783.

use std::cell::Cell;

use id_core::residency::{
    AssuranceDenyReason, AssuranceLevel, AssuredDecision, Decision, Declaration, DenyReason,
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, PrivacyClass, ResourceId, Scope,
    SubjectEvidence, evaluate, evaluate_declared, evaluate_transport_hops,
};

struct CountingVerifier {
    sig_ok: bool,
    revoked: bool,
    sig_calls: Cell<usize>,
    rev_calls: Cell<usize>,
}

impl CountingVerifier {
    const fn new(sig_ok: bool, revoked: bool) -> Self {
        Self {
            sig_ok,
            revoked,
            sig_calls: Cell::new(0),
            rev_calls: Cell::new(0),
        }
    }
}

impl EvidenceVerifier for CountingVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.sig_calls.set(self.sig_calls.get() + 1);
        self.sig_ok
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        self.rev_calls.set(self.rev_calls.get() + 1);
        self.revoked
    }
}

struct SerialRevocationVerifier<'a> {
    revoked_serial: &'a str,
}

impl EvidenceVerifier for SerialRevocationVerifier<'_> {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        evidence.serial == self.revoked_serial
    }
}

fn eu_policy() -> Policy {
    let mut policy = Policy::new(["root-ca".to_owned()]);
    for plane in Plane::ALL {
        policy = policy
            .allow(plane, &["eu"], &["eu-node-1", "eu-relay-1"])
            .trust_evidence_source(plane, "control-plane");
    }
    policy
}

fn make_evidence(plane: Plane, resource: &str, expires_at: u64, serial: &str) -> Evidence {
    Evidence {
        issuer: "root-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "control-plane".to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![0xA5, 0x5A],
    }
}

fn make_claim(
    subject: &str,
    plane: Plane,
    resource: &str,
    assurance: AssuranceLevel,
    expires_at: u64,
    serial: &str,
) -> SubjectEvidence {
    SubjectEvidence {
        subject: subject.to_owned(),
        assurance,
        basis: "operator-attestation-ref-1".to_owned(),
        privacy_class: PrivacyClass::VerdictOnly,
        placement_evidence: make_evidence(plane, resource, expires_at, serial),
    }
}

fn all_plane_evidence(expires_at: u64) -> Vec<Evidence> {
    Plane::ALL
        .iter()
        .enumerate()
        .map(|(idx, plane)| make_evidence(*plane, "eu-node-1", expires_at, &format!("ser-{idx}")))
        .collect()
}

fn hops_from_evidence(evs: &[Evidence]) -> Vec<Hop<'_>> {
    evs.iter()
        .map(|ev| Hop {
            plane: ev.plane,
            resource: ev.resource.clone(),
            evidence: Some(ev),
        })
        .collect()
}

#[test]
fn untrusted_issuer_short_circuits_before_verifier_callbacks() {
    let mut evs = all_plane_evidence(1_000);
    evs[0].issuer = "untrusted-peer".to_owned();
    let hops = hops_from_evidence(&evs);
    let verifier = CountingVerifier::new(true, false);

    let decision = evaluate(&Scope::Scoped(eu_policy()), &hops, 500, &verifier);
    assert_eq!(
        decision,
        Decision::Deny(vec![DenyReason::UntrustedIssuer(Plane::Storage)])
    );
    // Only the 3 trusted hops should reach signature_valid and revoked.
    assert_eq!(verifier.sig_calls.get(), 3);
    assert_eq!(verifier.rev_calls.get(), 3);
}

#[test]
fn check_hop_denial_precedence_is_strict_and_deterministic() {
    let mut policy = Policy::new(["root-ca".to_owned()]);
    policy.required = [Plane::Storage].into();
    policy = policy
        .allow(Plane::Storage, &["eu"], &["eu-node-1"])
        .trust_evidence_source(Plane::Storage, "control-plane");
    let scope = Scope::Scoped(policy);

    // 1. Missing evidence wins over everything else.
    let no_ev_hop = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("unlisted-node".to_owned()),
        evidence: None,
    }];
    let ok = CountingVerifier::new(true, false);
    assert_eq!(
        evaluate(&scope, &no_ev_hop, 999, &ok),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Storage)])
    );
    assert_eq!(ok.sig_calls.get(), 0);

    // 2. Construct an assertion violating every remaining check at once.
    let mut ev = Evidence {
        issuer: "rogue".to_owned(),
        resource: ResourceId("wrong-res".to_owned()),
        plane: Plane::Transport,
        jurisdiction: Jurisdiction("us".to_owned()),
        source: "self-report".to_owned(),
        expires_at: 10,
        serial: "s-bad".to_owned(),
        signature: Vec::new(),
    };
    let hop_res = ResourceId("eu-node-1".to_owned());

    // UntrustedIssuer beats BadSignature, Revoked, Expired, BindingMismatch, OutOfPolicy.
    let bad_and_rev = CountingVerifier::new(false, true);
    let hop = [Hop {
        plane: Plane::Storage,
        resource: hop_res.clone(),
        evidence: Some(&ev),
    }];
    assert_eq!(
        evaluate(&scope, &hop, 100, &bad_and_rev),
        Decision::Deny(vec![DenyReason::UntrustedIssuer(Plane::Storage)])
    );
    assert_eq!(bad_and_rev.sig_calls.get(), 0);
    assert_eq!(bad_and_rev.rev_calls.get(), 0);

    // Fix issuer -> BadSignature beats Revoked and skips revoked() callback.
    ev.issuer = "root-ca".to_owned();
    let hop = [Hop {
        plane: Plane::Storage,
        resource: hop_res.clone(),
        evidence: Some(&ev),
    }];
    assert_eq!(
        evaluate(&scope, &hop, 100, &bad_and_rev),
        Decision::Deny(vec![DenyReason::BadSignature(Plane::Storage)])
    );
    assert_eq!(bad_and_rev.sig_calls.get(), 1);
    assert_eq!(bad_and_rev.rev_calls.get(), 0);

    // Fix signature -> Revoked beats Expired.
    let rev_only = CountingVerifier::new(true, true);
    assert_eq!(
        evaluate(&scope, &hop, 100, &rev_only),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Storage)])
    );

    // Clear revocation -> Expired beats BindingMismatch.
    let clean = CountingVerifier::new(true, false);
    assert_eq!(
        evaluate(&scope, &hop, 100, &clean),
        Decision::Deny(vec![DenyReason::Expired(Plane::Storage)])
    );

    // Fix expiry -> BindingMismatch beats OutOfPolicy.
    ev.expires_at = 200;
    let hop = [Hop {
        plane: Plane::Storage,
        resource: hop_res.clone(),
        evidence: Some(&ev),
    }];
    assert_eq!(
        evaluate(&scope, &hop, 100, &clean),
        Decision::Deny(vec![DenyReason::BindingMismatch(Plane::Storage)])
    );

    // Fix plane and resource binding -> OutOfPolicy surfaces.
    ev.plane = Plane::Storage;
    ev.resource = hop_res.clone();
    let hop = [Hop {
        plane: Plane::Storage,
        resource: hop_res,
        evidence: Some(&ev),
    }];
    assert_eq!(
        evaluate(&scope, &hop, 100, &clean),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );
}

#[test]
fn offline_replay_clock_skew_and_u64_boundary_expiry() {
    let verifier = CountingVerifier::new(true, false);
    let scope = Scope::Scoped(eu_policy());

    // expires_at == 0 is already expired even at now == 0.
    let zero_evs = all_plane_evidence(0);
    let zero_hops = hops_from_evidence(&zero_evs);
    assert_eq!(
        evaluate(&scope, &zero_hops, 0, &verifier),
        Decision::Deny(vec![
            DenyReason::Expired(Plane::Storage),
            DenyReason::Expired(Plane::Processing),
            DenyReason::Expired(Plane::Transport),
            DenyReason::Expired(Plane::Metadata),
        ])
    );

    // expires_at == 1 allows at now == 0 and denies at now == 1.
    let one_evs = all_plane_evidence(1);
    let one_hops = hops_from_evidence(&one_evs);
    assert!(evaluate(&scope, &one_hops, 0, &verifier).is_allow());
    assert!(!evaluate(&scope, &one_hops, 1, &verifier).is_allow());

    // expires_at == u64::MAX allows at u64::MAX - 1 and denies at u64::MAX without overflow.
    let max_evs = all_plane_evidence(u64::MAX);
    let max_hops = hops_from_evidence(&max_evs);
    assert!(evaluate(&scope, &max_hops, u64::MAX - 1, &verifier).is_allow());
    assert!(!evaluate(&scope, &max_hops, u64::MAX, &verifier).is_allow());
}

#[test]
fn multi_hop_same_plane_fails_closed_when_any_hop_is_compromised() {
    let verifier = CountingVerifier::new(true, false);
    let scope = Scope::Scoped(eu_policy());

    let mut evs = all_plane_evidence(500);
    // Add a second Transport hop that is expired; the first valid Transport hop must not mask it.
    evs.push(make_evidence(
        Plane::Transport,
        "eu-relay-1",
        100,
        "ser-stale",
    ));
    let hops = hops_from_evidence(&evs);
    assert_eq!(
        evaluate(&scope, &hops, 250, &verifier),
        Decision::Deny(vec![DenyReason::Expired(Plane::Transport)])
    );

    // Replace the second Transport hop with a fresh but non-allowlisted relay.
    evs.pop();
    evs.push(make_evidence(
        Plane::Transport,
        "rogue-relay",
        500,
        "ser-rogue",
    ));
    let hops = hops_from_evidence(&evs);
    assert_eq!(
        evaluate(&scope, &hops, 250, &verifier),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Transport)])
    );
}

#[test]
fn serial_bound_revocation_isolates_replayed_credential_across_hops() {
    let scope = Scope::Scoped(eu_policy());
    let verifier = SerialRevocationVerifier {
        revoked_serial: "revoked-42",
    };

    let mut evs = all_plane_evidence(1_000);
    evs[1].serial = "revoked-42".to_owned();
    let hops = hops_from_evidence(&evs);
    assert_eq!(
        evaluate(&scope, &hops, 500, &verifier),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Processing)])
    );

    // Rotating the serial restores admission for the same resource and plane.
    evs[1].serial = "fresh-43".to_owned();
    let hops = hops_from_evidence(&evs);
    assert_eq!(evaluate(&scope, &hops, 500, &verifier), Decision::Allow);
}

#[test]
fn evaluate_declared_enforces_subject_isolation_and_assurance_before_placement() {
    let decl = Declaration {
        scope: Scope::Scoped(eu_policy()),
        subject: "alice".to_owned(),
        min_assurance: AssuranceLevel::OrgAttested,
    };

    // Bob has ProviderVerified claims on every plane; Alice has only a SelfDeclared
    // Storage claim whose placement evidence is also expired.
    let mut claims: Vec<SubjectEvidence> = Plane::ALL
        .iter()
        .map(|p| {
            make_claim(
                "bob",
                *p,
                "eu-node-1",
                AssuranceLevel::ProviderVerified,
                1_000,
                "bob-1",
            )
        })
        .collect();
    claims.push(make_claim(
        "alice",
        Plane::Storage,
        "eu-node-1",
        AssuranceLevel::SelfDeclared,
        10,
        "alice-stale",
    ));

    let verifier = CountingVerifier::new(false, true);
    let decision = evaluate_declared(&decl, &claims, 500, &verifier);
    assert_eq!(
        decision,
        AssuredDecision::AssuranceDenied(vec![
            AssuranceDenyReason::BelowAssuranceBar {
                plane: Plane::Storage,
                required: AssuranceLevel::OrgAttested,
                offered: AssuranceLevel::SelfDeclared,
            },
            AssuranceDenyReason::NoSubjectEvidence(Plane::Processing),
            AssuranceDenyReason::NoSubjectEvidence(Plane::Transport),
            AssuranceDenyReason::NoSubjectEvidence(Plane::Metadata),
        ])
    );
    // Assurance pre-step rejects before invoking placement verifier callbacks.
    assert_eq!(verifier.sig_calls.get(), 0);
    assert_eq!(verifier.rev_calls.get(), 0);
}

#[test]
fn evaluate_transport_hops_narrows_to_transport_and_rejects_unlisted_relays() {
    let decl = Declaration {
        scope: Scope::Scoped(eu_policy()),
        subject: "alice".to_owned(),
        min_assurance: AssuranceLevel::OrgAttested,
    };
    let verifier = CountingVerifier::new(true, false);

    // A below-bar expired Storage claim is ignored by evaluate_transport_hops when
    // valid Transport claims cover the controlled forwarding hops.
    let claims = vec![
        make_claim(
            "alice",
            Plane::Storage,
            "eu-node-1",
            AssuranceLevel::SelfDeclared,
            1,
            "storage-low",
        ),
        make_claim(
            "alice",
            Plane::Transport,
            "eu-relay-1",
            AssuranceLevel::OrgAttested,
            1_000,
            "relay-ok",
        ),
    ];
    assert_eq!(
        evaluate_transport_hops(&decl, &claims, 500, &verifier),
        AssuredDecision::Allow
    );

    // Adding an unlisted second transport relay causes fail-closed OutOfPolicy denial.
    let mut mixed = claims;
    mixed.push(make_claim(
        "alice",
        Plane::Transport,
        "external-relay-9",
        AssuranceLevel::ProviderVerified,
        1_000,
        "relay-out",
    ));
    assert_eq!(
        evaluate_transport_hops(&decl, &mixed, 500, &verifier),
        AssuredDecision::Deny(vec![DenyReason::OutOfPolicy(Plane::Transport)])
    );
}

#[test]
fn unscoped_empty_evidence_allows_while_scoped_empty_required_denies() {
    let verifier = CountingVerifier::new(true, false);

    let unscoped = Declaration {
        scope: Scope::Unscoped,
        subject: "alice".to_owned(),
        min_assurance: AssuranceLevel::ProviderVerified,
    };
    assert_eq!(
        evaluate_declared(&unscoped, &[], 500, &verifier),
        AssuredDecision::Allow
    );
    assert_eq!(
        evaluate_transport_hops(&unscoped, &[], 500, &verifier),
        AssuredDecision::Allow
    );

    // Supplying a below-bar claim on an Unscoped declaration still triggers AssuranceDenied.
    let low_claim = [make_claim(
        "alice",
        Plane::Storage,
        "eu-node-1",
        AssuranceLevel::SelfDeclared,
        1_000,
        "low-1",
    )];
    assert_eq!(
        evaluate_declared(&unscoped, &low_claim, 500, &verifier),
        AssuredDecision::AssuranceDenied(vec![AssuranceDenyReason::BelowAssuranceBar {
            plane: Plane::Storage,
            required: AssuranceLevel::ProviderVerified,
            offered: AssuranceLevel::SelfDeclared,
        }])
    );

    // Scoped policy with empty required planes fails closed with NoRequiredPlanes.
    let mut empty_req_policy = eu_policy();
    empty_req_policy.required.clear();
    let empty_req_decl = Declaration {
        scope: Scope::Scoped(empty_req_policy),
        subject: "alice".to_owned(),
        min_assurance: AssuranceLevel::SelfDeclared,
    };
    assert_eq!(
        evaluate_declared(&empty_req_decl, &[], 500, &verifier),
        AssuredDecision::Deny(vec![DenyReason::NoRequiredPlanes])
    );
}
