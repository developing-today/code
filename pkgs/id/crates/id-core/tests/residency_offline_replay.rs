//! Defensive offline-replay verification tests for `id_core::residency` (#5529).
//!
//! Covers fail-closed scoped defaults, missing required planes, deterministic
//! per-hop denial precedence (no evidence, untrusted issuer, bad signature,
//! revoked, expired), strict `now < expires_at` boundary enforcement, cross-plane
//! and cross-resource evidence replay rejection, and out-of-policy checks.

use std::collections::BTreeSet;

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId,
    Scope, evaluate,
};

struct StubVerifier {
    valid_sigs: BTreeSet<String>,
    revoked_serials: BTreeSet<String>,
}

impl StubVerifier {
    fn allowing(serials: &[&str]) -> Self {
        Self {
            valid_sigs: serials.iter().map(|s| (*s).to_owned()).collect(),
            revoked_serials: BTreeSet::new(),
        }
    }

    fn revoke(mut self, serial: &str) -> Self {
        self.revoked_serials.insert(serial.to_owned());
        self
    }
}

impl EvidenceVerifier for StubVerifier {
    fn signature_valid(&self, evidence: &Evidence) -> bool {
        self.valid_sigs.contains(&evidence.serial)
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serials.contains(&evidence.serial)
    }
}

fn eu_policy() -> Policy {
    Policy::new(["root-eu".to_owned()])
        .allow(Plane::Storage, &["eu"], &["store-eu-1"])
        .trust_evidence_source(Plane::Storage, "control-plane")
        .allow(Plane::Processing, &["eu"], &["host-eu-1"])
        .trust_evidence_source(Plane::Processing, "control-plane")
        .allow(Plane::Transport, &["eu"], &["relay-eu-1"])
        .trust_evidence_source(Plane::Transport, "control-plane")
        .allow(Plane::Metadata, &["eu"], &["log-eu-1"])
        .trust_evidence_source(Plane::Metadata, "control-plane")
}

fn ev(plane: Plane, resource: &str, serial: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "root-eu".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "control-plane".to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![0xAB; 64],
    }
}

#[test]
fn unscoped_allows_while_default_scoped_and_empty_required_fail_closed() {
    let verifier = StubVerifier::allowing(&[]);

    // Unscoped content is always allowed even with no hops.
    assert_eq!(
        evaluate(&Scope::Unscoped, &[], 1_000, &verifier),
        Decision::Allow
    );

    // Default scoped policy requires all four planes and fails closed.
    let default_scoped = Scope::Scoped(Policy::default());
    assert_eq!(
        evaluate(&default_scoped, &[], 1_000, &verifier),
        Decision::Deny(vec![
            DenyReason::PlaneUnknown(Plane::Storage),
            DenyReason::PlaneUnknown(Plane::Processing),
            DenyReason::PlaneUnknown(Plane::Transport),
            DenyReason::PlaneUnknown(Plane::Metadata),
        ])
    );

    // A scoped policy with empty `required` set has an undefined boundary and must fail closed.
    let mut empty_req = eu_policy();
    empty_req.required.clear();
    assert_eq!(
        evaluate(&Scope::Scoped(empty_req), &[], 1_000, &verifier),
        Decision::Deny(vec![DenyReason::NoRequiredPlanes])
    );
}

#[test]
fn all_four_planes_valid_allows_and_single_missing_plane_denies() {
    let policy = eu_policy();
    let verifier = StubVerifier::allowing(&["s1", "p1", "t1", "m1"]);

    let e_store = ev(Plane::Storage, "store-eu-1", "s1", 2_000);
    let e_proc = ev(Plane::Processing, "host-eu-1", "p1", 2_000);
    let e_trans = ev(Plane::Transport, "relay-eu-1", "t1", 2_000);
    let e_meta = ev(Plane::Metadata, "log-eu-1", "m1", 2_000);

    let full_hops = [
        Hop {
            plane: Plane::Storage,
            resource: ResourceId("store-eu-1".to_owned()),
            evidence: Some(&e_store),
        },
        Hop {
            plane: Plane::Processing,
            resource: ResourceId("host-eu-1".to_owned()),
            evidence: Some(&e_proc),
        },
        Hop {
            plane: Plane::Transport,
            resource: ResourceId("relay-eu-1".to_owned()),
            evidence: Some(&e_trans),
        },
        Hop {
            plane: Plane::Metadata,
            resource: ResourceId("log-eu-1".to_owned()),
            evidence: Some(&e_meta),
        },
    ];
    assert!(evaluate(&Scope::Scoped(policy.clone()), &full_hops, 1_500, &verifier).is_allow());

    // Dropping the metadata hop leaves a required plane unproven.
    assert_eq!(
        evaluate(&Scope::Scoped(policy), &full_hops[..3], 1_500, &verifier),
        Decision::Deny(vec![DenyReason::PlaneUnknown(Plane::Metadata)])
    );
}

#[test]
fn trust_root_signature_and_revocation_precedence() {
    let mut policy = eu_policy();
    policy.required = [Plane::Storage].into_iter().collect();

    let verifier = StubVerifier::allowing(&["good-revoked"]).revoke("good-revoked");

    // No evidence -> NoEvidence.
    let no_ev = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: None,
    }];
    assert_eq!(
        evaluate(&Scope::Scoped(policy.clone()), &no_ev, 1_000, &verifier),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Storage)])
    );

    // Untrusted issuer takes precedence even if evidence is also expired.
    let mut untrusted = ev(Plane::Storage, "store-eu-1", "good-revoked", 500);
    untrusted.issuer = "peer-self-claim".to_owned();
    let hop_untrusted = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&untrusted),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy.clone()),
            &hop_untrusted,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::UntrustedIssuer(Plane::Storage)])
    );

    // Trusted issuer with bad signature -> BadSignature.
    let bad_sig = ev(Plane::Storage, "store-eu-1", "unknown-serial", 2_000);
    let hop_bad_sig = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&bad_sig),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy.clone()),
            &hop_bad_sig,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::BadSignature(Plane::Storage)])
    );

    // Trusted issuer with valid signature but revoked serial -> Revoked.
    let revoked = ev(Plane::Storage, "store-eu-1", "good-revoked", 2_000);
    let hop_revoked = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&revoked),
    }];
    assert_eq!(
        evaluate(&Scope::Scoped(policy), &hop_revoked, 1_000, &verifier),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Storage)])
    );
}

#[test]
fn expiry_boundary_exact_equality_and_clock_advance_deny() {
    let mut policy = eu_policy();
    policy.required = [Plane::Transport].into_iter().collect();
    let verifier = StubVerifier::allowing(&["t1"]);

    let evidence = ev(Plane::Transport, "relay-eu-1", "t1", 5_000);
    let hops = [Hop {
        plane: Plane::Transport,
        resource: ResourceId("relay-eu-1".to_owned()),
        evidence: Some(&evidence),
    }];

    // Valid strictly while now < expires_at.
    assert!(evaluate(&Scope::Scoped(policy.clone()), &hops, 4_999, &verifier).is_allow());

    // Exact boundary now == expires_at and beyond must deny with Expired.
    assert_eq!(
        evaluate(&Scope::Scoped(policy.clone()), &hops, 5_000, &verifier),
        Decision::Deny(vec![DenyReason::Expired(Plane::Transport)])
    );
    assert_eq!(
        evaluate(&Scope::Scoped(policy), &hops, 5_001, &verifier),
        Decision::Deny(vec![DenyReason::Expired(Plane::Transport)])
    );
}

#[test]
fn cross_plane_and_cross_resource_evidence_replay_denied() {
    let mut policy = eu_policy();
    policy.required = [Plane::Processing].into_iter().collect();
    let verifier = StubVerifier::allowing(&["s1", "p1"]);

    // Storage evidence replayed onto a Processing hop must fail BindingMismatch.
    let store_ev = ev(Plane::Storage, "host-eu-1", "s1", 2_000);
    let cross_plane_hop = [Hop {
        plane: Plane::Processing,
        resource: ResourceId("host-eu-1".to_owned()),
        evidence: Some(&store_ev),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy.clone()),
            &cross_plane_hop,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::BindingMismatch(Plane::Processing)])
    );

    // Evidence bound to host-eu-1 replayed for host-eu-2 must fail BindingMismatch.
    let proc_ev = ev(Plane::Processing, "host-eu-1", "p1", 2_000);
    let cross_resource_hop = [Hop {
        plane: Plane::Processing,
        resource: ResourceId("host-eu-2".to_owned()),
        evidence: Some(&proc_ev),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy),
            &cross_resource_hop,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::BindingMismatch(Plane::Processing)])
    );
}

#[test]
fn out_of_policy_jurisdiction_empty_label_source_and_unlisted_resource_denied() {
    let mut policy = eu_policy().allow(Plane::Storage, &[""], &["store-eu-1"]);
    policy.required = [Plane::Storage].into_iter().collect();
    let verifier = StubVerifier::allowing(&["s1"]);

    // Empty jurisdiction label is never valid even if mistakenly allow-listed.
    let mut empty_jur = ev(Plane::Storage, "store-eu-1", "s1", 2_000);
    empty_jur.jurisdiction = Jurisdiction(String::new());
    let hop_empty_jur = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&empty_jur),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy.clone()),
            &hop_empty_jur,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );

    // Unlisted jurisdiction fails OutOfPolicy.
    let mut us_jur = ev(Plane::Storage, "store-eu-1", "s1", 2_000);
    us_jur.jurisdiction = Jurisdiction("us".to_owned());
    let hop_us = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&us_jur),
    }];
    assert_eq!(
        evaluate(&Scope::Scoped(policy.clone()), &hop_us, 1_000, &verifier),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );

    // Untrusted evidence source fails OutOfPolicy.
    let mut bad_source = ev(Plane::Storage, "store-eu-1", "s1", 2_000);
    bad_source.source = "unverified-geoip".to_owned();
    let hop_source = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-1".to_owned()),
        evidence: Some(&bad_source),
    }];
    assert_eq!(
        evaluate(
            &Scope::Scoped(policy.clone()),
            &hop_source,
            1_000,
            &verifier
        ),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );

    // Unlisted resource fails OutOfPolicy even when evidence binds to that resource.
    let unlisted_res = ev(Plane::Storage, "store-eu-rogue", "s1", 2_000);
    let hop_unlisted = [Hop {
        plane: Plane::Storage,
        resource: ResourceId("store-eu-rogue".to_owned()),
        evidence: Some(&unlisted_res),
    }];
    assert_eq!(
        evaluate(&Scope::Scoped(policy), &hop_unlisted, 1_000, &verifier),
        Decision::Deny(vec![DenyReason::OutOfPolicy(Plane::Storage)])
    );
}
