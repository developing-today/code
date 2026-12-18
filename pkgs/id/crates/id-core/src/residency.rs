//! Residency policy vocabulary and a pure evaluator (#3398 design step 1, issue #5529).
//!
//! Design: `doc/2026-11-01_design_id3398.md`. Nothing here touches the network, a store or a
//! protocol, so no route changes behaviour. Later steps call [`evaluate`] before send, accept,
//! persist, queue, execute and retry.
//!
//! The rules, from the design:
//!
//! - A scope is explicit. [`Scope::Unscoped`] content is always allowed here (today's behaviour).
//! - A scoped path is denied unless every required plane has current, trusted, resource-bound
//!   evidence in a permitted jurisdiction. Missing, unknown, expired, revoked and mismatched
//!   evidence all deny.
//! - Evidence counts only when its issuer is one of the operator's configured trust roots and the
//!   operator's [`EvidenceVerifier`] accepts it. A peer's own location statement is never
//!   evidence, and a signature proves authorship, not physical location.
//! - Planes are independent: storage evidence never satisfies processing, transport or metadata.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One of the four separately modelled boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Plane {
    /// Journals, modules, replicas, backups, caches, queues and recovery copies.
    Storage,
    /// A host running a request, world turn, indexer or native/Wasm program.
    Processing,
    /// A network peer, relay, bridge, proxy or store-and-forward hop.
    Transport,
    /// Discovery, logs, traces, metrics and other descriptive exhaust.
    Metadata,
}

impl Plane {
    /// All independent policy planes; used by the fail-closed default policy.
    pub const ALL: [Plane; 4] = [
        Plane::Storage,
        Plane::Processing,
        Plane::Transport,
        Plane::Metadata,
    ];
}

/// A jurisdiction label such as `"eu"`. Compared exactly; an empty label is never valid.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Jurisdiction(pub String);

/// The service or resource a path uses: a store, host, relay or telemetry sink.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub String);

/// Whether content is residency-scoped. Scope is assigned locally; a peer cannot remove it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    /// Existing behavior for content without an explicit residency policy.
    Unscoped,
    /// Content governed by the supplied policy.
    Scoped(Policy),
}

/// What one plane permits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanePolicy {
    /// Jurisdictions permitted for this plane.
    pub jurisdictions: BTreeSet<Jurisdiction>,
    /// Evidence sources the operator accepts for this plane.
    pub evidence_sources: BTreeSet<String>,
    /// Permitted resource identities. Empty permits no resources.
    pub resources: BTreeSet<ResourceId>,
}

impl Default for PlanePolicy {
    fn default() -> Self {
        Self {
            jurisdictions: BTreeSet::new(),
            evidence_sources: BTreeSet::new(),
            resources: BTreeSet::new(),
        }
    }
}

/// Per-plane residency policy. A plane not listed in `planes` permits nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Allow-lists for individual planes. An omitted plane permits nothing.
    pub planes: BTreeMap<Plane, PlanePolicy>,
    /// Planes a path must prove. Defaults to all four.
    pub required: BTreeSet<Plane>,
    /// Issuers this operator trusts for evidence under this policy.
    pub trust_roots: BTreeSet<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            planes: BTreeMap::new(),
            required: Plane::ALL.into_iter().collect(),
            trust_roots: BTreeSet::new(),
        }
    }
}

impl Policy {
    /// Build a default-deny policy requiring evidence for every plane.
    pub fn new(trust_roots: impl IntoIterator<Item = String>) -> Self {
        Self {
            planes: BTreeMap::new(),
            required: Plane::ALL.into_iter().collect(),
            trust_roots: trust_roots.into_iter().collect(),
        }
    }

    /// Add allowed jurisdictions and resource identities for one plane.
    pub fn allow(mut self, plane: Plane, jurisdictions: &[&str], resources: &[&str]) -> Self {
        let p = self.planes.entry(plane).or_default();
        p.jurisdictions
            .extend(jurisdictions.iter().map(|j| Jurisdiction((*j).into())));
        p.resources
            .extend(resources.iter().map(|r| ResourceId((*r).into())));
        self
    }

    /// Add an operator-approved evidence source for a plane.
    pub fn trust_evidence_source(mut self, plane: Plane, source: &str) -> Self {
        self.planes
            .entry(plane)
            .or_default()
            .evidence_sources
            .insert(source.into());
        self
    }
}

/// An issuer's assertion that a resource sits in a jurisdiction for a plane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// Locally trusted identity of the evidence issuer.
    pub issuer: String,
    /// Resource this evidence is bound to.
    pub resource: ResourceId,
    /// Plane this evidence establishes.
    pub plane: Plane,
    /// Claimed location of the bound resource.
    pub jurisdiction: Jurisdiction,
    /// Evidence source (e.g. provider control plane or contract record).
    pub source: String,
    /// Unix seconds; evidence is valid while `now < expires_at`.
    pub expires_at: u64,
    /// Issuer-assigned identifier, checked by the verifier for revocation.
    pub serial: String,
    /// Authenticated assertion bytes interpreted by the operator's verifier.
    pub signature: Vec<u8>,
}

/// Operator-side check of an assertion's signature and revocation state. Implementations decide
/// whether the issuer's record is trustworthy; the evaluator only enforces the outcome.
pub trait EvidenceVerifier {
    /// Validate that this issuer authenticated this exact assertion.
    fn signature_valid(&self, evidence: &Evidence) -> bool;
    /// Report whether the assertion or its issuer has been revoked.
    fn revoked(&self, evidence: &Evidence) -> bool;
}

/// One resource a path touches on one plane, and the evidence offered for it.
#[derive(Clone, Debug)]
pub struct Hop<'a> {
    /// Boundary plane crossed by this hop.
    pub plane: Plane,
    /// Exact service/resource used by this hop.
    pub resource: ResourceId,
    /// Placement evidence supplied for this resource and plane.
    pub evidence: Option<&'a Evidence>,
}

/// Why a path was denied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyReason {
    /// A scoped policy has no required planes, so its boundary is undefined.
    NoRequiredPlanes,
    /// A required plane has no hop at all, so its placement is unknown.
    PlaneUnknown(Plane),
    /// The hop has no placement evidence.
    NoEvidence(Plane),
    /// The evidence issuer is not in the local policy's trust roots.
    UntrustedIssuer(Plane),
    /// The operator's verifier rejected the signature.
    BadSignature(Plane),
    /// The operator's verifier reports this evidence revoked.
    Revoked(Plane),
    /// The evidence is no longer fresh.
    Expired(Plane),
    /// Evidence is for another resource or plane than the hop uses.
    BindingMismatch(Plane),
    /// The plane or resource is not permitted by the policy.
    OutOfPolicy(Plane),
}

/// The outcome of a residency check: allowed, or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Every required plane and hop was allowed.
    Allow,
    /// One or more path checks failed.
    Deny(Vec<DenyReason>),
}

impl Decision {
    /// Whether the path is allowed.
    pub fn is_allow(&self) -> bool {
        matches!(self, Decision::Allow)
    }
}

/// Evaluate a path. Every hop is checked, and every required plane must be covered. Denial lists
/// every reason found. Nothing is persisted or sent here.
pub fn evaluate(
    scope: &Scope,
    hops: &[Hop<'_>],
    now: u64,
    verifier: &dyn EvidenceVerifier,
) -> Decision {
    let policy = match scope {
        Scope::Unscoped => return Decision::Allow,
        Scope::Scoped(p) => p,
    };
    let mut reasons = Vec::new();
    if policy.required.is_empty() {
        reasons.push(DenyReason::NoRequiredPlanes);
    }
    for plane in &policy.required {
        if !hops.iter().any(|h| h.plane == *plane) {
            reasons.push(DenyReason::PlaneUnknown(*plane));
        }
    }
    for hop in hops {
        if let Some(r) = check_hop(policy, hop, now, verifier) {
            reasons.push(r);
        }
    }
    if reasons.is_empty() {
        Decision::Allow
    } else {
        Decision::Deny(reasons)
    }
}

fn check_hop(
    policy: &Policy,
    hop: &Hop<'_>,
    now: u64,
    verifier: &dyn EvidenceVerifier,
) -> Option<DenyReason> {
    let plane = hop.plane;
    let Some(ev) = hop.evidence else {
        return Some(DenyReason::NoEvidence(plane));
    };
    if !policy.trust_roots.contains(&ev.issuer) {
        return Some(DenyReason::UntrustedIssuer(plane));
    }
    if !verifier.signature_valid(ev) {
        return Some(DenyReason::BadSignature(plane));
    }
    if verifier.revoked(ev) {
        return Some(DenyReason::Revoked(plane));
    }
    if now >= ev.expires_at {
        return Some(DenyReason::Expired(plane));
    }
    if ev.plane != plane || ev.resource != hop.resource {
        return Some(DenyReason::BindingMismatch(plane));
    }
    let Some(pp) = policy.planes.get(&plane) else {
        return Some(DenyReason::OutOfPolicy(plane));
    };
    if ev.jurisdiction.0.is_empty()
        || !pp.jurisdictions.contains(&ev.jurisdiction)
        || !pp.evidence_sources.contains(&ev.source)
        || !pp.resources.contains(&hop.resource)
    {
        return Some(DenyReason::OutOfPolicy(plane));
    }
    None
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    struct V {
        sig_ok: bool,
        revoked: bool,
    }
    impl EvidenceVerifier for V {
        fn signature_valid(&self, _: &Evidence) -> bool {
            self.sig_ok
        }
        fn revoked(&self, _: &Evidence) -> bool {
            self.revoked
        }
    }
    const OK: V = V {
        sig_ok: true,
        revoked: false,
    };

    fn policy() -> Policy {
        let mut p = Policy::new(["root".to_string()]);
        for pl in Plane::ALL {
            p = p
                .allow(pl, &["eu"], &["r"])
                .trust_evidence_source(pl, "control-plane");
        }
        p
    }

    fn ev(plane: Plane, res: &str) -> Evidence {
        Evidence {
            issuer: "root".into(),
            resource: ResourceId(res.into()),
            plane,
            jurisdiction: Jurisdiction("eu".into()),
            source: "control-plane".into(),
            expires_at: 100,
            serial: "1".into(),
            signature: vec![],
        }
    }

    fn evs() -> Vec<Evidence> {
        Plane::ALL.iter().map(|p| ev(*p, "r")).collect()
    }

    fn hops(evs: &[Evidence]) -> Vec<Hop<'_>> {
        evs.iter()
            .map(|e| Hop {
                plane: e.plane,
                resource: e.resource.clone(),
                evidence: Some(e),
            })
            .collect()
    }

    fn run(evs: &[Evidence], now: u64, v: &V) -> Decision {
        evaluate(&Scope::Scoped(policy()), &hops(evs), now, v)
    }

    #[test]
    fn unscoped_always_allowed() {
        assert!(evaluate(&Scope::Unscoped, &[], 0, &OK).is_allow());
    }

    #[test]
    fn full_evidence_allows() {
        assert!(run(&evs(), 50, &OK).is_allow());
    }

    #[test]
    fn missing_plane_is_unknown_and_denied() {
        let e = evs();
        let h = hops(&e[..3]);
        let d = evaluate(&Scope::Scoped(policy()), &h, 50, &OK);
        assert_eq!(
            d,
            Decision::Deny(vec![DenyReason::PlaneUnknown(Plane::Metadata)])
        );
    }

    #[test]
    fn no_hops_denied() {
        assert!(!evaluate(&Scope::Scoped(policy()), &[], 50, &OK).is_allow());
    }

    #[test]
    fn default_scoped_policy_is_fail_closed() {
        assert!(!evaluate(&Scope::Scoped(Policy::default()), &[], 50, &OK).is_allow());
    }

    #[test]
    fn empty_required_plane_set_is_denied() {
        let mut p = policy();
        p.required.clear();
        assert_eq!(
            evaluate(&Scope::Scoped(p), &[], 50, &OK),
            Decision::Deny(vec![DenyReason::NoRequiredPlanes])
        );
    }

    #[test]
    fn storage_evidence_does_not_cover_other_planes() {
        let e = ev(Plane::Storage, "r");
        let h: Vec<_> = Plane::ALL
            .iter()
            .map(|p| Hop {
                plane: *p,
                resource: ResourceId("r".into()),
                evidence: Some(&e),
            })
            .collect();
        let decision = evaluate(&Scope::Scoped(policy()), &h, 50, &OK);
        assert!(!decision.is_allow());
        let Decision::Deny(r) = decision else {
            return;
        };
        assert_eq!(r.len(), 3);
        assert!(
            r.iter()
                .all(|x| matches!(x, DenyReason::BindingMismatch(_)))
        );
    }

    #[test]
    fn expired_denied_at_boundary() {
        assert!(!run(&evs(), 100, &OK).is_allow());
        assert!(run(&evs(), 99, &OK).is_allow());
    }

    #[test]
    fn revoked_and_bad_signature_denied() {
        let rev = V {
            sig_ok: true,
            revoked: true,
        };
        let bad = V {
            sig_ok: false,
            revoked: false,
        };
        assert!(
            matches!(run(&evs(), 50, &rev), Decision::Deny(r) if r.contains(&DenyReason::Revoked(Plane::Storage)))
        );
        assert!(
            matches!(run(&evs(), 50, &bad), Decision::Deny(r) if r.contains(&DenyReason::BadSignature(Plane::Storage)))
        );
    }

    #[test]
    fn untrusted_issuer_denied() {
        let mut e = evs();
        e[0].issuer = "peer-self".into();
        assert!(
            matches!(run(&e, 50, &OK), Decision::Deny(r) if r == vec![DenyReason::UntrustedIssuer(Plane::Storage)])
        );
    }

    #[test]
    fn missing_evidence_denied() {
        let e = evs();
        let mut h = hops(&e);
        h[1].evidence = None;
        assert_eq!(
            evaluate(&Scope::Scoped(policy()), &h, 50, &OK),
            Decision::Deny(vec![DenyReason::NoEvidence(Plane::Processing)])
        );
    }

    #[test]
    fn wrong_resource_binding_denied() {
        let e = evs();
        let mut h = hops(&e);
        h[2].resource = ResourceId("other".into());
        assert_eq!(
            evaluate(&Scope::Scoped(policy()), &h, 50, &OK),
            Decision::Deny(vec![DenyReason::BindingMismatch(Plane::Transport)])
        );
    }

    #[test]
    fn out_of_policy_jurisdiction_and_resource_denied() {
        let mut e = evs();
        e[3].jurisdiction = Jurisdiction("us".into());
        assert!(
            matches!(run(&e, 50, &OK), Decision::Deny(r) if r == vec![DenyReason::OutOfPolicy(Plane::Metadata)])
        );
        let p = Policy::new(["root".to_string()]).allow(Plane::Storage, &["eu"], &["other"]);
        let mut p2 = p;
        p2.required = [Plane::Storage].into();
        let e = vec![ev(Plane::Storage, "r")];
        assert!(!evaluate(&Scope::Scoped(p2), &hops(&e), 50, &OK).is_allow());
    }

    #[test]
    fn unsupported_evidence_source_is_denied() {
        let mut e = evs();
        e[0].source = "unverified-screenshot".into();
        assert!(matches!(
            run(&e, 50, &OK),
            Decision::Deny(r) if r == vec![DenyReason::OutOfPolicy(Plane::Storage)]
        ));
    }

    #[test]
    fn plane_absent_from_policy_denied() {
        let mut p = Policy::new(["root".to_string()]);
        p.required = [Plane::Storage].into();
        let e = vec![ev(Plane::Storage, "r")];
        assert!(!evaluate(&Scope::Scoped(p), &hops(&e), 50, &OK).is_allow());
    }

    #[test]
    fn empty_jurisdiction_never_valid() {
        let mut e = evs();
        e[0].jurisdiction = Jurisdiction(String::new());
        let mut p = policy();
        p = p.allow(Plane::Storage, &[""], &[]);
        assert!(!evaluate(&Scope::Scoped(p), &hops(&e), 50, &OK).is_allow());
    }

    #[test]
    fn empty_resource_allowlist_denies() {
        let e = vec![ev(Plane::Storage, "r")];
        let p = Policy::new(["root".to_string()]).allow(Plane::Storage, &["eu"], &[]);
        let mut p = p;
        p.required = [Plane::Storage].into();
        assert!(!evaluate(&Scope::Scoped(p), &hops(&e), 50, &OK).is_allow());
    }

    #[test]
    fn reevaluation_after_expiry_denies_retry() {
        let e = evs();
        assert!(run(&e, 10, &OK).is_allow());
        assert!(!run(&e, 200, &OK).is_allow());
    }
}

// ---------------------------------------------------------------------------
// Evidence assurance layer (#5683 step 1, issue #7783).
//
// Design: `doc/2026-11-08_design_id5683.md` §3/§9 (PR #7781). Additive only:
// [`evaluate`] keeps its signature and semantics, [`Evidence`] keeps its
// public shape, and no second evaluator exists — the pre-step below maps a
// declaration plus subject evidence to the [`Hop`]s `evaluate()` consumes
// and checks the declaration's minimum assurance bar before delegating.
// Assurance is an operator-side judgement about how a claim was established,
// not a cryptographic property: a signature proves authorship, not truth
// (design §3.2; #5876 evidence model: levels are stored, never inferred,
// and nothing auto-promotes).

/// How strongly a subject claim was established (design §3.2, #5876 §2).
/// Ordered: a higher level satisfies a lower minimum bar; a lower level
/// never satisfies a higher one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssuranceLevel {
    /// `Self` in the design: the subject says so; no independent check (L0).
    SelfDeclared,
    /// An organisation the operator trusts vouches for the subject (L1).
    OrgAttested,
    /// A trusted third party verified a document or fact (L2).
    ProviderVerified,
}

/// What of a claim may be revealed downstream (design §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyClass {
    /// The value is stored and readable only by explicitly named readers.
    Exact,
    /// Only a derived form (e.g. country, not address) is stored.
    Derived,
    /// Nothing is stored beyond "satisfies boundary X at time T".
    VerdictOnly,
}

/// A subject-oriented claim envelope (design §3.1). It wraps — never
/// changes — the placement [`Evidence`] for the resource/plane the claim
/// is about, and carries the assurance metadata the placement record
/// deliberately does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectEvidence {
    /// The user, org, server or world the claim is about.
    pub subject: String,
    /// How strongly this claim was established; stored, never inferred.
    pub assurance: AssuranceLevel,
    /// Structured provenance: what basis the claim rests on — a reference
    /// (e.g. a document-check type or attestation reference), never the
    /// raw document or value.
    pub basis: String,
    /// What of this claim may be revealed downstream.
    pub privacy_class: PrivacyClass,
    /// The unchanged placement evidence, when the claim is about a
    /// resource's placement on a plane.
    pub placement_evidence: Evidence,
}

impl SubjectEvidence {
    /// The hop this claim offers to [`evaluate`]: its placement evidence
    /// bound to that evidence's own plane and resource.
    pub fn hop(&self) -> Hop<'_> {
        Hop {
            plane: self.placement_evidence.plane,
            resource: self.placement_evidence.resource.clone(),
            evidence: Some(&self.placement_evidence),
        }
    }
}

/// The minimum a scope declares it accepts for a subject (design §2.3's
/// `evidence_req`, reduced to step 1's assurance bar).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    /// The residency scope this declaration enforces.
    pub scope: Scope,
    /// The subject this declaration judges.
    pub subject: String,
    /// Minimum assurance a claim must carry to satisfy this declaration.
    pub min_assurance: AssuranceLevel,
}

/// Why the assurance pre-step rejected a path. A typed reason deliberately
/// distinct from [`DenyReason`]: an assurance-bar failure is not a
/// placement failure, and callers must be able to tell them apart (the
/// remedy differs — supply stronger evidence, not different placement).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssuranceDenyReason {
    /// A claim for the declared subject was below the declaration's bar.
    BelowAssuranceBar {
        /// Plane the below-bar claim was offered for.
        plane: Plane,
        /// The declaration's minimum assurance.
        required: AssuranceLevel,
        /// The assurance the claim actually carried.
        offered: AssuranceLevel,
    },
    /// No claim for the declared subject covered this required plane.
    NoSubjectEvidence(Plane),
}

/// Outcome of the assurance pre-step: either the assurance layer rejected
/// the path itself, or [`evaluate`]'s placement decision stands as-is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssuredDecision {
    /// Bar met and every placement check allowed.
    Allow,
    /// Bar met; placement denied for these reasons.
    Deny(Vec<DenyReason>),
    /// The assurance bar itself rejected the path; placement was not
    /// reached as an allowing decision and can never override this.
    AssuranceDenied(Vec<AssuranceDenyReason>),
}

impl AssuredDecision {
    /// Whether the path is allowed.
    pub fn is_allow(&self) -> bool {
        matches!(self, AssuredDecision::Allow)
    }
}

/// Thin pre-step before [`evaluate`] (design §9): check the declaration's
/// assurance bar over the subject evidence offered for its subject, map
/// the surviving claims to hops, and delegate placement to `evaluate()`
/// unchanged.
///
/// Fail-closed on assurance: any claim for the subject below the bar, or
/// a required plane with no claim for the subject, yields
/// [`AssuredDecision::AssuranceDenied`] — never `Allow` — regardless of
/// how good the placement evidence is. Claims about other subjects are
/// ignored: one subject's evidence never satisfies another's declaration.
pub fn evaluate_declared(
    declaration: &Declaration,
    evidence: &[SubjectEvidence],
    now: u64,
    verifier: &dyn EvidenceVerifier,
) -> AssuredDecision {
    let claims: Vec<&SubjectEvidence> = evidence
        .iter()
        .filter(|e| e.subject == declaration.subject)
        .collect();
    let mut reasons = Vec::new();
    for claim in &claims {
        if claim.assurance < declaration.min_assurance {
            reasons.push(AssuranceDenyReason::BelowAssuranceBar {
                plane: claim.placement_evidence.plane,
                required: declaration.min_assurance,
                offered: claim.assurance,
            });
        }
    }
    if let Scope::Scoped(policy) = &declaration.scope {
        for plane in &policy.required {
            if !claims.iter().any(|c| c.placement_evidence.plane == *plane) {
                reasons.push(AssuranceDenyReason::NoSubjectEvidence(*plane));
            }
        }
    }
    if !reasons.is_empty() {
        return AssuredDecision::AssuranceDenied(reasons);
    }
    let hops: Vec<Hop<'_>> = claims.iter().map(|c| c.hop()).collect();
    match evaluate(&declaration.scope, &hops, now, verifier) {
        Decision::Allow => AssuredDecision::Allow,
        Decision::Deny(r) => AssuredDecision::Deny(r),
    }
}

/// Check the application-controlled transport hops a bridge, federation
/// peer, or relay will use before it sends or forwards scoped content.
///
/// The supplied claims must describe every controlled transport resource
/// on this path (for example, the local bridge and selected relay). This
/// check requires at least one transport claim even when the declaration's
/// policy does not list transport as a required plane, and it evaluates no
/// other planes. Each claim remains subject-bound and must satisfy the
/// declaration's assurance bar; placement is delegated to
/// [`evaluate_declared`] so issuer, freshness, resource binding, and policy
/// allow-lists use the same rules as other residency checks. Physical
/// Internet underlay routing is not established by this API.
///
/// Unscoped content remains allowed without consulting transport claims.
pub fn evaluate_transport_hops(
    declaration: &Declaration,
    evidence: &[SubjectEvidence],
    now: u64,
    verifier: &dyn EvidenceVerifier,
) -> AssuredDecision {
    let mut transport_declaration = declaration.clone();
    if let Scope::Scoped(policy) = &mut transport_declaration.scope {
        policy.required = [Plane::Transport].into_iter().collect();
    }
    let transport_evidence: Vec<_> = evidence
        .iter()
        .filter(|claim| claim.placement_evidence.plane == Plane::Transport)
        .cloned()
        .collect();
    evaluate_declared(&transport_declaration, &transport_evidence, now, verifier)
}

#[cfg(test)]
mod assurance_tests {
    use super::*;

    struct OkVerifier;
    impl EvidenceVerifier for OkVerifier {
        fn signature_valid(&self, _: &Evidence) -> bool {
            true
        }
        fn revoked(&self, _: &Evidence) -> bool {
            false
        }
    }
    const OKV: OkVerifier = OkVerifier;

    fn policy() -> Policy {
        let mut p = Policy::new(["root".to_string()]);
        for pl in Plane::ALL {
            p = p
                .allow(pl, &["eu"], &["r"])
                .trust_evidence_source(pl, "control-plane");
        }
        p
    }

    fn claim(subject: &str, plane: Plane, assurance: AssuranceLevel) -> SubjectEvidence {
        SubjectEvidence {
            subject: subject.into(),
            assurance,
            basis: "attestation-ref".into(),
            privacy_class: PrivacyClass::VerdictOnly,
            placement_evidence: Evidence {
                issuer: "root".into(),
                resource: ResourceId("r".into()),
                plane,
                jurisdiction: Jurisdiction("eu".into()),
                source: "control-plane".into(),
                expires_at: 100,
                serial: "1".into(),
                signature: vec![],
            },
        }
    }

    fn claims(subject: &str, assurance: AssuranceLevel) -> Vec<SubjectEvidence> {
        Plane::ALL
            .iter()
            .map(|p| claim(subject, *p, assurance))
            .collect()
    }

    fn declaration(min: AssuranceLevel) -> Declaration {
        Declaration {
            scope: Scope::Scoped(policy()),
            subject: "alice".into(),
            min_assurance: min,
        }
    }

    const LEVELS: [AssuranceLevel; 3] = [
        AssuranceLevel::SelfDeclared,
        AssuranceLevel::OrgAttested,
        AssuranceLevel::ProviderVerified,
    ];

    /// Oracle (acceptance, issue #7783): for any evidence below the
    /// declared bar, the decision is never Allow — checked exhaustively
    /// over every (offered, required) level pair and every plane subset
    /// carrying the below-bar claim.
    #[test]
    fn property_below_bar_never_allows() {
        for offered in LEVELS {
            for required in LEVELS {
                let ev = claims("alice", offered);
                let d = evaluate_declared(&declaration(required), &ev, 50, &OKV);
                if offered < required {
                    assert!(
                        !d.is_allow(),
                        "offered {offered:?} below bar {required:?} must not allow"
                    );
                    assert!(
                        matches!(d, AssuredDecision::AssuranceDenied(_)),
                        "below-bar rejection must be the typed assurance reason, got {d:?}"
                    );
                } else {
                    assert!(d.is_allow(), "offered {offered:?} meets bar {required:?}");
                }
            }
        }
        // A single below-bar plane among at-bar claims still never allows.
        for plane in Plane::ALL {
            let mut ev = claims("alice", AssuranceLevel::ProviderVerified);
            for c in &mut ev {
                if c.placement_evidence.plane == plane {
                    c.assurance = AssuranceLevel::SelfDeclared;
                }
            }
            let d = evaluate_declared(&declaration(AssuranceLevel::OrgAttested), &ev, 50, &OKV);
            assert!(!d.is_allow(), "below-bar claim on {plane:?} must not allow");
        }
    }

    #[test]
    fn assurance_rejection_is_typed_and_names_the_bar() {
        let ev = claims("alice", AssuranceLevel::SelfDeclared);
        let d = evaluate_declared(
            &declaration(AssuranceLevel::ProviderVerified),
            &ev,
            50,
            &OKV,
        );
        let AssuredDecision::AssuranceDenied(reasons) = d else {
            assert!(false, "expected assurance denial, got {d:?}");
            return;
        };
        assert_eq!(reasons.len(), Plane::ALL.len());
        assert!(reasons.iter().all(|r| matches!(
            r,
            AssuranceDenyReason::BelowAssuranceBar {
                required: AssuranceLevel::ProviderVerified,
                offered: AssuranceLevel::SelfDeclared,
                ..
            }
        )));
    }

    #[test]
    fn at_bar_claims_delegate_to_placement_evaluate() {
        // At the bar with good placement: Allow (existing evaluator).
        let ev = claims("alice", AssuranceLevel::OrgAttested);
        assert!(
            evaluate_declared(&declaration(AssuranceLevel::OrgAttested), &ev, 50, &OKV).is_allow()
        );
        // At the bar but expired placement evidence: the placement
        // evaluator's own DenyReason surfaces, not an assurance denial.
        let d = evaluate_declared(&declaration(AssuranceLevel::OrgAttested), &ev, 100, &OKV);
        assert!(matches!(d, AssuredDecision::Deny(_)), "got {d:?}");
    }

    #[test]
    fn transport_hop_check_requires_resource_bound_transport_evidence() {
        // Oracle: the declaration's transport allow-list and
        // evaluate_declared's assurance and placement rules. Non-transport
        // evidence cannot satisfy a forwarding hop.
        let mut decl = declaration(AssuranceLevel::OrgAttested);
        if let Scope::Scoped(policy) = &mut decl.scope {
            policy.required.clear();
            policy.required.insert(Plane::Storage);
        }
        let storage_only = vec![claim("alice", Plane::Storage, AssuranceLevel::OrgAttested)];
        assert_eq!(
            evaluate_transport_hops(&decl, &storage_only, 50, &OKV),
            AssuredDecision::AssuranceDenied(vec![AssuranceDenyReason::NoSubjectEvidence(
                Plane::Transport
            )])
        );

        let valid = vec![claim(
            "alice",
            Plane::Transport,
            AssuranceLevel::OrgAttested,
        )];
        assert_eq!(
            evaluate_transport_hops(&decl, &valid, 50, &OKV),
            AssuredDecision::Allow
        );

        let mut mismatched = valid;
        mismatched[0].placement_evidence.resource = ResourceId("different-relay".into());
        // SubjectEvidence::hop() binds Hop.resource to placement_evidence.resource, so offering
        // an unallowlisted relay yields OutOfPolicy(Transport).
        assert_eq!(
            evaluate_transport_hops(&decl, &mismatched, 50, &OKV),
            AssuredDecision::Deny(vec![DenyReason::OutOfPolicy(Plane::Transport)])
        );
        // Offering that evidence for a different hop resource triggers BindingMismatch(Transport).
        if let Scope::Scoped(ref policy) = decl.scope {
            let mut transport_policy = policy.clone();
            transport_policy.required = [Plane::Transport].into_iter().collect();
            let mismatched_hop = [Hop {
                plane: Plane::Transport,
                resource: ResourceId("r".into()),
                evidence: Some(&mismatched[0].placement_evidence),
            }];
            assert_eq!(
                evaluate(
                    &Scope::Scoped(transport_policy),
                    &mismatched_hop,
                    50,
                    &OKV
                ),
                Decision::Deny(vec![DenyReason::BindingMismatch(Plane::Transport)])
            );
        }
    }

    proptest::proptest! {
        /// Oracle: a resource-bound transport claim is usable only while its
        /// evidence is fresh (`now < expires_at`); expiration never admits a hop.
        #[test]
        fn property_transport_evidence_never_allows_after_expiry(expires_at in 0u64..100) {
            let mut ev = claim("alice", Plane::Transport, AssuranceLevel::OrgAttested);
            ev.placement_evidence.expires_at = expires_at;
            let decision = evaluate_transport_hops(
                &declaration(AssuranceLevel::OrgAttested),
                &[ev],
                50,
                &OKV,
            );
            proptest::prop_assert_eq!(
                decision.is_allow(),
                expires_at > 50,
                "only unexpired transport evidence may admit a hop"
            );
        }
    }

    #[test]
    fn other_subjects_evidence_never_satisfies_a_declaration() {
        let ev = claims("bob", AssuranceLevel::ProviderVerified);
        let d = evaluate_declared(&declaration(AssuranceLevel::SelfDeclared), &ev, 50, &OKV);
        assert!(!d.is_allow());
        assert!(
            matches!(d, AssuredDecision::AssuranceDenied(_)),
            "got {d:?}"
        );
    }

    #[test]
    fn unscoped_declaration_still_requires_the_bar() {
        let mut decl = declaration(AssuranceLevel::OrgAttested);
        decl.scope = Scope::Unscoped;
        let ev = claims("alice", AssuranceLevel::SelfDeclared);
        assert!(!evaluate_declared(&decl, &ev, 50, &OKV).is_allow());
        let ev = claims("alice", AssuranceLevel::OrgAttested);
        assert!(evaluate_declared(&decl, &ev, 50, &OKV).is_allow());
    }

    #[test]
    fn assurance_levels_are_ordered_as_designed() {
        assert!(AssuranceLevel::SelfDeclared < AssuranceLevel::OrgAttested);
        assert!(AssuranceLevel::OrgAttested < AssuranceLevel::ProviderVerified);
    }
}
