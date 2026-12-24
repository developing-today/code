//! Separately signed, measured performance evidence bound to a platform
//! declaration without changing that declaration's canonical v1 bytes.

use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _};
use sha2::{Digest as _, Sha256};

use crate::platform_declaration::SignedPlatformDeclaration;

/// Version of the signed performance evidence sidecar.
pub const PERFORMANCE_EVIDENCE_FORMAT_VERSION: u32 = 1;

/// Domain separator for the performance evidence v1 signature.
const PERFORMANCE_EVIDENCE_DOMAIN: &[u8] = b"id.platform-performance-evidence.v1";

/// Typed performance evidence for one pinned guest/runtime, workload, and host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformPerformanceEvidence {
    /// Evidence sidecar format version.
    pub format_version: u32,
    /// SHA-256 digest of the unchanged PlatformDeclaration v1 canonical bytes.
    pub base_declaration_digest: String,
    /// Guest package or application identity/version.
    pub guest: String,
    /// Pinned guest version or content digest.
    pub guest_version: String,
    /// Runtime name and exact version used for the measurement.
    pub runtime: String,
    /// Pinned runtime version.
    pub runtime_version: String,
    /// Deterministic workload fixture identifier and version.
    pub fixture: String,
    /// Version of the deterministic workload fixture.
    pub fixture_version: String,
    /// SHA-256 digest of the fixture inputs.
    pub fixture_digest: String,
    /// Number of entities in the workload.
    pub entity_count: u64,
    /// Number of update operations in the workload.
    pub update_count: u64,
    /// Sorted, unique query profile exercised by the fixture.
    pub query_profile: Vec<String>,
    /// Sorted, unique component access profile observed by the fixture.
    pub component_access: Vec<String>,
    /// Stable name for the measured host profile.
    pub host_profile: String,
    /// Host CPU model.
    pub cpu_model: String,
    /// Number of host CPU cores available to the runtime.
    pub cpu_cores: u32,
    /// Host memory available to the runtime in bytes.
    pub memory_bytes: u64,
    /// Host operating system and release.
    pub os_release: String,
    /// Minimum reproducible update throughput observed, in updates/second.
    pub minimum_updates_per_second: u64,
    /// Number of measurement samples used to establish the bound.
    pub sample_count: u32,
    /// Duration of each measurement window in milliseconds.
    pub measurement_window_ms: u64,
}

impl PlatformPerformanceEvidence {
    /// Canonical bytes signed by the platform identity.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        append_bytes(&mut bytes, PERFORMANCE_EVIDENCE_DOMAIN);
        bytes.extend_from_slice(&self.format_version.to_be_bytes());
        append_string(&mut bytes, &self.base_declaration_digest);
        append_string(&mut bytes, &self.guest);
        append_string(&mut bytes, &self.guest_version);
        append_string(&mut bytes, &self.runtime);
        append_string(&mut bytes, &self.runtime_version);
        append_string(&mut bytes, &self.fixture);
        append_string(&mut bytes, &self.fixture_version);
        append_string(&mut bytes, &self.fixture_digest);
        bytes.extend_from_slice(&self.entity_count.to_be_bytes());
        bytes.extend_from_slice(&self.update_count.to_be_bytes());
        append_strings(&mut bytes, &self.query_profile);
        append_strings(&mut bytes, &self.component_access);
        append_string(&mut bytes, &self.host_profile);
        append_string(&mut bytes, &self.cpu_model);
        bytes.extend_from_slice(&self.cpu_cores.to_be_bytes());
        bytes.extend_from_slice(&self.memory_bytes.to_be_bytes());
        append_string(&mut bytes, &self.os_release);
        bytes.extend_from_slice(&self.minimum_updates_per_second.to_be_bytes());
        bytes.extend_from_slice(&self.sample_count.to_be_bytes());
        bytes.extend_from_slice(&self.measurement_window_ms.to_be_bytes());
        bytes
    }
}

/// Signed performance evidence. The platform declaration identity is the signer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedPlatformPerformanceEvidence {
    /// The measured, typed evidence.
    pub evidence: PlatformPerformanceEvidence,
    /// Ed25519 signature over `evidence.canonical_bytes()`.
    pub signature: [u8; 64],
}

impl SignedPlatformPerformanceEvidence {
    /// Sign evidence with the platform identity key.
    #[must_use]
    pub fn sign(evidence: PlatformPerformanceEvidence, key: &SigningKey) -> Self {
        let signature = key.sign(&evidence.canonical_bytes()).to_bytes();
        Self {
            evidence,
            signature,
        }
    }
}

/// Verified evidence state. Missing evidence remains explicitly unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformanceEvidenceStatus<'a> {
    /// No measured evidence was supplied; no performance guarantee is inferred.
    Unknown,
    /// Evidence whose signature and base declaration binding were checked.
    Verified(&'a PlatformPerformanceEvidence),
}

/// Why performance evidence was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceEvidenceRefusal {
    /// Evidence format this implementation does not read.
    UnsupportedFormat(u32),
    /// The evidence names a different declaration digest.
    BaseDeclarationMismatch,
    /// The signed base declaration failed its v1 signature or format checks.
    InvalidBaseDeclaration,
    /// The signature does not verify against the platform identity.
    BadSignature,
    /// A required field is empty or malformed.
    InvalidField(&'static str),
    /// A measurement needed to establish a throughput bound is zero.
    ZeroMeasurement(&'static str),
    /// A signed profile list is empty, unsorted, or contains a duplicate.
    InvalidProfile(&'static str),
    /// The evidence was measured on a different host profile than requested.
    HostProfileMismatch { expected: String, observed: String },
    /// The verified measurement did not exercise the requested input fixture.
    FixtureDigestMismatch {
        /// Expected SHA-256 digest of workload fixture inputs.
        expected: String,
        /// Verified SHA-256 digest on the supplied sidecar.
        observed: String,
    },
    /// The requested minimum update throughput must be positive.
    InvalidRequiredThroughput,
}

/// A measured resource that can prevent a requested performance budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformanceLimitDimension {
    /// The signed minimum updates per second is below the requested budget.
    UpdateThroughput,
}

impl PerformanceLimitDimension {
    /// Stable machine-readable dimension name for diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UpdateThroughput => "update_throughput",
        }
    }
}

/// Performance result for one requested host profile and update budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceBudgetStatus {
    /// No signed measurement was supplied; performance remains unknown.
    Unknown,
    /// Verified evidence meets the requested minimum update throughput.
    MeetsBudget {
        /// Required update throughput, in updates per second.
        required_updates_per_second: u64,
        /// Signed minimum observed throughput, in updates per second.
        observed_updates_per_second: u64,
    },
    /// Verified evidence is functionally valid but below the requested rate.
    BelowBudget {
        /// Required update throughput, in updates per second.
        required_updates_per_second: u64,
        /// Signed minimum observed throughput, in updates per second.
        observed_updates_per_second: u64,
        /// The measured dimension that prevents meeting the request.
        limiting_dimension: PerformanceLimitDimension,
    },
    /// Evidence could not be trusted for this declaration or host request.
    Refused(PerformanceEvidenceRefusal),
}

impl PerformanceBudgetStatus {
    /// True only when verified evidence meets the requested budget.
    #[must_use]
    pub const fn meets_budget(&self) -> bool {
        matches!(self, Self::MeetsBudget { .. })
    }
}

/// Classify optional evidence. Absence is unknown; supplied evidence is trusted
/// only after its shape, declaration digest, and signature are validated.
pub fn classify_performance_evidence<'a>(
    declaration: &SignedPlatformDeclaration,
    evidence: Option<&'a SignedPlatformPerformanceEvidence>,
) -> Result<PerformanceEvidenceStatus<'a>, PerformanceEvidenceRefusal> {
    declaration
        .verify_and_validate(None)
        .map_err(|_| PerformanceEvidenceRefusal::InvalidBaseDeclaration)?;
    let Some(signed) = evidence else {
        return Ok(PerformanceEvidenceStatus::Unknown);
    };
    signed.verify_for(declaration)?;
    Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
}

/// Assess a signed evidence sidecar against one named host and required
/// minimum throughput. This is deliberately separate from functional
/// capability compatibility; absent evidence remains [`PerformanceBudgetStatus::Unknown`].
pub fn assess_update_budget(
    declaration: &SignedPlatformDeclaration,
    evidence: Option<&SignedPlatformPerformanceEvidence>,
    expected_host_profile: &str,
    required_updates_per_second: u64,
) -> PerformanceBudgetStatus {
    if expected_host_profile.trim().is_empty() {
        return PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
            "expected_host_profile",
        ));
    }
    if required_updates_per_second == 0 {
        return PerformanceBudgetStatus::Refused(
            PerformanceEvidenceRefusal::InvalidRequiredThroughput,
        );
    }
    let verified = match classify_performance_evidence(declaration, evidence) {
        Ok(status) => status,
        Err(refusal) => return PerformanceBudgetStatus::Refused(refusal),
    };
    let PerformanceEvidenceStatus::Verified(verified) = verified else {
        return PerformanceBudgetStatus::Unknown;
    };
    if verified.host_profile != expected_host_profile {
        return PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
            expected: expected_host_profile.to_owned(),
            observed: verified.host_profile.clone(),
        });
    }
    classify_update_rate(
        required_updates_per_second,
        verified.minimum_updates_per_second,
    )
}

/// Assess update throughput only for the expected input fixture and host.
///
/// The digest is compared with a verified sidecar, not with caller-supplied
/// claims from an unverified result. No sidecar still means unknown. This does
/// not predict presentation cadence or performance on another workload.
pub fn assess_fixture_update_budget(
    declaration: &SignedPlatformDeclaration,
    evidence: Option<&SignedPlatformPerformanceEvidence>,
    expected_host_profile: &str,
    expected_fixture_digest: &str,
    required_updates_per_second: u64,
) -> PerformanceBudgetStatus {
    if !is_sha256_hex(expected_fixture_digest) {
        return PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
            "expected_fixture_digest",
        ));
    }
    let assessment = assess_update_budget(
        declaration,
        evidence,
        expected_host_profile,
        required_updates_per_second,
    );
    if matches!(
        assessment,
        PerformanceBudgetStatus::MeetsBudget { .. } | PerformanceBudgetStatus::BelowBudget { .. }
    ) && let Some(signed) = evidence
        && signed.evidence.fixture_digest != expected_fixture_digest
    {
        return PerformanceBudgetStatus::Refused(
            PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: expected_fixture_digest.to_owned(),
                observed: signed.evidence.fixture_digest.clone(),
            },
        );
    }
    assessment
}

/// Caller-selected minimum sampling quality for an update budget comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerformanceSamplingFloor {
    /// Minimum number of independent measurement samples expected by the caller.
    pub samples: std::num::NonZeroU32,
    /// Minimum duration of each measurement window, in milliseconds.
    pub window_ms: std::num::NonZeroU64,
}

/// Verified evidence was too thin for a budget verdict under the selected floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsufficientPerformanceSampling {
    /// Signed sample count observed in the evidence.
    pub observed_samples: u32,
    /// Signed measurement window length observed in the evidence.
    pub observed_window_ms: u64,
}

/// Compare a verified fixture and host only when its sampling meets the floor.
///
/// Unknown evidence and trust/identity refusals retain their usual status.
/// A verified but undersampled result is distinct from a measured rate that
/// genuinely missed the budget. This does not prove sampling independence.
///
/// # Errors
/// Returns the observed sampling values when the sidecar matches and verifies
/// but does not meet either requested minimum.
pub fn assess_sampled_fixture_update_budget(
    declaration: &SignedPlatformDeclaration,
    evidence: Option<&SignedPlatformPerformanceEvidence>,
    expected_host_profile: &str,
    expected_fixture_digest: &str,
    required_updates_per_second: u64,
    floor: PerformanceSamplingFloor,
) -> Result<PerformanceBudgetStatus, InsufficientPerformanceSampling> {
    let status = assess_fixture_update_budget(
        declaration,
        evidence,
        expected_host_profile,
        expected_fixture_digest,
        required_updates_per_second,
    );
    if matches!(
        status,
        PerformanceBudgetStatus::MeetsBudget { .. } | PerformanceBudgetStatus::BelowBudget { .. }
    ) && let Some(signed) = evidence
    {
        let signed = &signed.evidence;
        if signed.sample_count < floor.samples.get()
            || signed.measurement_window_ms < floor.window_ms.get()
        {
            return Err(InsufficientPerformanceSampling {
                observed_samples: signed.sample_count,
                observed_window_ms: signed.measurement_window_ms,
            });
        }
    }
    Ok(status)
}

fn classify_update_rate(
    required_updates_per_second: u64,
    observed_updates_per_second: u64,
) -> PerformanceBudgetStatus {
    if observed_updates_per_second >= required_updates_per_second {
        PerformanceBudgetStatus::MeetsBudget {
            required_updates_per_second,
            observed_updates_per_second,
        }
    } else {
        PerformanceBudgetStatus::BelowBudget {
            required_updates_per_second,
            observed_updates_per_second,
            limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
        }
    }
}

impl SignedPlatformPerformanceEvidence {
    /// Verify the evidence shape, its declaration digest, and its signature.
    pub fn verify_for(
        &self,
        declaration: &SignedPlatformDeclaration,
    ) -> Result<(), PerformanceEvidenceRefusal> {
        declaration
            .verify_and_validate(None)
            .map_err(|_| PerformanceEvidenceRefusal::InvalidBaseDeclaration)?;
        let base = &declaration.declaration;
        let evidence = &self.evidence;
        if evidence.format_version != PERFORMANCE_EVIDENCE_FORMAT_VERSION {
            return Err(PerformanceEvidenceRefusal::UnsupportedFormat(
                evidence.format_version,
            ));
        }
        if !is_sha256_hex(&evidence.base_declaration_digest)
            || evidence.base_declaration_digest != base.digest()
        {
            return Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch);
        }
        validate_evidence(evidence)?;
        let key = base
            .identity
            .verifying_key()
            .map_err(|_| PerformanceEvidenceRefusal::BadSignature)?;
        let signature = Signature::from_bytes(&self.signature);
        key.verify(&evidence.canonical_bytes(), &signature)
            .map_err(|_| PerformanceEvidenceRefusal::BadSignature)
    }
}

impl PlatformPerformanceEvidence {
    /// SHA-256 content address of this evidence's canonical bytes.
    #[must_use]
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.canonical_bytes());
        to_hex(&hasher.finalize())
    }
}

fn validate_evidence(
    evidence: &PlatformPerformanceEvidence,
) -> Result<(), PerformanceEvidenceRefusal> {
    if !is_sha256_hex(&evidence.fixture_digest) {
        return Err(PerformanceEvidenceRefusal::InvalidField("fixture_digest"));
    }
    for (name, value) in [
        ("guest", evidence.guest.as_str()),
        ("guest_version", evidence.guest_version.as_str()),
        ("runtime", evidence.runtime.as_str()),
        ("runtime_version", evidence.runtime_version.as_str()),
        ("fixture", evidence.fixture.as_str()),
        ("fixture_version", evidence.fixture_version.as_str()),
        ("host_profile", evidence.host_profile.as_str()),
        ("cpu_model", evidence.cpu_model.as_str()),
        ("os_release", evidence.os_release.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(PerformanceEvidenceRefusal::InvalidField(name));
        }
    }
    validate_profile("query_profile", &evidence.query_profile)?;
    validate_profile("component_access", &evidence.component_access)?;
    for (name, value) in [
        ("entity_count", evidence.entity_count),
        ("update_count", evidence.update_count),
        ("cpu_cores", u64::from(evidence.cpu_cores)),
        ("memory_bytes", evidence.memory_bytes),
        (
            "minimum_updates_per_second",
            evidence.minimum_updates_per_second,
        ),
        ("sample_count", u64::from(evidence.sample_count)),
        ("measurement_window_ms", evidence.measurement_window_ms),
    ] {
        if value == 0 {
            return Err(PerformanceEvidenceRefusal::ZeroMeasurement(name));
        }
    }
    Ok(())
}

fn validate_profile(
    name: &'static str,
    values: &[String],
) -> Result<(), PerformanceEvidenceRefusal> {
    if values.is_empty()
        || values.iter().any(|value| value.trim().is_empty())
        || values.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(PerformanceEvidenceRefusal::InvalidProfile(name));
    }
    Ok(())
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn append_bytes(out: &mut Vec<u8>, value: &[u8]) {
    let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(value);
}

fn append_string(out: &mut Vec<u8>, value: &str) {
    append_bytes(out, value.as_bytes());
}

fn append_strings(out: &mut Vec<u8>, values: &[String]) {
    let len = u32::try_from(values.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    for value in values {
        append_string(out, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declaration::ProviderIdentity;
    use crate::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
    use ed25519_dalek::{Signer as _, SigningKey};

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn declaration() -> SignedPlatformDeclaration {
        SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key().verifying_key()),
                1,
                1_700_000_000,
            ),
            &key(),
        )
    }

    fn evidence(declaration: &SignedPlatformDeclaration) -> PlatformPerformanceEvidence {
        PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: declaration.declaration.digest(),
            guest: "roc-world-example".to_string(),
            guest_version: "sha256:guest-fixture-v1".to_string(),
            runtime: "roc-wasm".to_string(),
            runtime_version: "1.0.0".to_string(),
            fixture: "ecs-entity-query".to_string(),
            fixture_version: "1".to_string(),
            fixture_digest: "a".repeat(64),
            entity_count: 10_000,
            update_count: 100_000,
            query_profile: vec!["position.iter".to_string(), "velocity.get".to_string()],
            component_access: vec!["position:read".to_string(), "velocity:read".to_string()],
            host_profile: "runner-x86_64-a".to_string(),
            cpu_model: "Example CPU".to_string(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.1".to_string(),
            minimum_updates_per_second: 50_000,
            sample_count: 5,
            measurement_window_ms: 1_000,
        }
    }

    #[test]
    fn absent_evidence_is_unknown() {
        assert_eq!(
            classify_performance_evidence(&declaration(), None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
    }

    #[test]
    fn valid_signed_evidence_is_verified_for_its_declaration() {
        let declaration = declaration();
        let signed = SignedPlatformPerformanceEvidence::sign(evidence(&declaration), &key());
        assert!(matches!(
            classify_performance_evidence(&declaration, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));
    }

    #[test]
    fn changed_payload_or_base_declaration_is_refused() {
        let declaration = declaration();
        let signed = SignedPlatformPerformanceEvidence::sign(evidence(&declaration), &key());
        let mut changed = signed.clone();
        changed.evidence.minimum_updates_per_second += 1;
        assert_eq!(
            changed.verify_for(&declaration),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        let mut wrong_base = signed;
        wrong_base.evidence.base_declaration_digest = "b".repeat(64);
        wrong_base.signature = key()
            .sign(&wrong_base.evidence.canonical_bytes())
            .to_bytes();
        assert_eq!(
            wrong_base.verify_for(&declaration),
            Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
        );
    }

    #[test]
    fn invalid_measurements_and_profiles_are_refused() {
        let declaration = declaration();
        let mut unsupported = evidence(&declaration);
        unsupported.format_version += 1;
        let signed = SignedPlatformPerformanceEvidence::sign(unsupported, &key());
        assert_eq!(
            signed.verify_for(&declaration),
            Err(PerformanceEvidenceRefusal::UnsupportedFormat(
                PERFORMANCE_EVIDENCE_FORMAT_VERSION + 1
            ))
        );

        let mut invalid = evidence(&declaration);
        invalid.minimum_updates_per_second = 0;
        let signed = SignedPlatformPerformanceEvidence::sign(invalid, &key());
        assert_eq!(
            signed.verify_for(&declaration),
            Err(PerformanceEvidenceRefusal::ZeroMeasurement(
                "minimum_updates_per_second"
            ))
        );

        let mut invalid = evidence(&declaration);
        invalid.query_profile.swap(0, 1);
        let signed = SignedPlatformPerformanceEvidence::sign(invalid, &key());
        assert_eq!(
            signed.verify_for(&declaration),
            Err(PerformanceEvidenceRefusal::InvalidProfile("query_profile"))
        );
    }

    #[test]
    fn canonical_evidence_has_no_presentation_cadence_field() {
        let declaration = declaration();
        let evidence = evidence(&declaration);
        let canonical = evidence.canonical_bytes();
        assert_eq!(evidence.digest().len(), 64);
        assert!(
            !canonical
                .windows(b"refresh".len())
                .any(|window| window == b"refresh")
        );
        assert!(
            !canonical
                .windows(b"frame-rate".len())
                .any(|window| window == b"frame-rate")
        );
    }

    proptest::proptest! {
        #[test]
        fn update_budget_uses_the_signed_minimum_as_its_threshold(
            required in 1_u64..u64::MAX,
            observed in 1_u64..u64::MAX,
        ) {
            let status = classify_update_rate(required, observed);

            // Oracle: the minimum signed updates/second meets the requested
            // budget iff it is at least the required threshold.
            proptest::prop_assert_eq!(
                status.meets_budget(),
                observed >= required,
            );
            if observed < required {
                proptest::prop_assert_eq!(
                    status,
                    PerformanceBudgetStatus::BelowBudget {
                        required_updates_per_second: required,
                        observed_updates_per_second: observed,
                        limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                    },
                );
            }
        }
    }

    #[test]
    fn update_budget_requires_the_expected_signed_input_fixture_when_requested() {
        let declaration = declaration();
        let facts = evidence(&declaration);
        let signed = SignedPlatformPerformanceEvidence::sign(facts.clone(), &key());
        let host = facts.host_profile.as_str();
        let digest = facts.fixture_digest.as_str();
        assert!(
            assess_fixture_update_budget(&declaration, Some(&signed), host, digest, 1)
                .meets_budget()
        );
        assert_eq!(
            assess_fixture_update_budget(&declaration, None, host, digest, 1),
            PerformanceBudgetStatus::Unknown,
        );
        let other = if digest == "c".repeat(64) {
            "d".repeat(64)
        } else {
            "c".repeat(64)
        };
        assert_eq!(
            assess_fixture_update_budget(&declaration, Some(&signed), host, &other, 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: other,
                observed: facts.fixture_digest,
            }),
        );
        assert_eq!(
            assess_fixture_update_budget(&declaration, Some(&signed), host, "wrong", 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
                "expected_fixture_digest",
            )),
        );
    }

    #[test]
    fn sampling_floor_distinguishes_insufficient_evidence_from_below_budget()
    -> Result<(), std::num::TryFromIntError> {
        let declaration = declaration();
        let facts = evidence(&declaration);
        let signed = SignedPlatformPerformanceEvidence::sign(facts.clone(), &key());
        let floor = |samples: u32, window_ms: u64| -> Result<_, std::num::TryFromIntError> {
            Ok(PerformanceSamplingFloor {
                samples: samples.try_into()?,
                window_ms: window_ms.try_into()?,
            })
        };
        let assess = |sidecar, rate, floor| {
            assess_sampled_fixture_update_budget(
                &declaration,
                sidecar,
                &facts.host_profile,
                &facts.fixture_digest,
                rate,
                floor,
            )
        };

        assert!(
            assess(Some(&signed), 50_000, floor(5, 1_000)?)
                .is_ok_and(|status| status.meets_budget())
        );
        assert!(matches!(
            assess(Some(&signed), 50_001, floor(5, 1_000)?),
            Ok(PerformanceBudgetStatus::BelowBudget { .. }),
        ));
        for required in [floor(6, 1_000)?, floor(5, 1_001)?] {
            assert_eq!(
                assess(Some(&signed), 50_001, required),
                Err(InsufficientPerformanceSampling {
                    observed_samples: 5,
                    observed_window_ms: 1_000,
                }),
            );
        }
        assert_eq!(
            assess(None, 1, floor(6, 1_001)?),
            Ok(PerformanceBudgetStatus::Unknown)
        );
        Ok(())
    }

    #[test]
    fn sampling_floor_does_not_mask_mismatched_measurement_context()
    -> Result<(), std::num::TryFromIntError> {
        let declaration = declaration();
        let facts = evidence(&declaration);
        let signed = SignedPlatformPerformanceEvidence::sign(facts.clone(), &key());
        let other_host = "runner-x86_64-b";
        let other_fixture = "b".repeat(64);
        let floor = PerformanceSamplingFloor {
            samples: (facts.sample_count + 1).try_into()?,
            window_ms: (facts.measurement_window_ms + 1).try_into()?,
        };
        let assess = |host: &str, fixture: &str| {
            assess_sampled_fixture_update_budget(
                &declaration,
                Some(&signed),
                host,
                fixture,
                facts.minimum_updates_per_second,
                floor,
            )
        };

        assert_eq!(
            assess(&facts.host_profile, &facts.fixture_digest),
            Err(InsufficientPerformanceSampling {
                observed_samples: facts.sample_count,
                observed_window_ms: facts.measurement_window_ms,
            }),
        );
        assert_eq!(
            assess(&facts.host_profile, &other_fixture),
            Ok(PerformanceBudgetStatus::Refused(
                PerformanceEvidenceRefusal::FixtureDigestMismatch {
                    expected: other_fixture.clone(),
                    observed: facts.fixture_digest.clone(),
                },
            )),
        );
        for fixture in [&facts.fixture_digest, &other_fixture] {
            assert_eq!(
                assess(other_host, fixture),
                Ok(PerformanceBudgetStatus::Refused(
                    PerformanceEvidenceRefusal::HostProfileMismatch {
                        expected: other_host.to_owned(),
                        observed: facts.host_profile.clone(),
                    },
                )),
            );
        }
        Ok(())
    }

    #[test]
    fn existing_platform_declaration_v1_fixture_stays_byte_stable() {
        let signed = declaration();
        assert_eq!(
            signed.declaration.digest(),
            "4079d5164ff110997051c1d3ff7db2c8e9ebe344447877aecd5a85cebb7b343d"
        );
        assert_eq!(
            to_hex(&signed.signature),
            "d9e647842f30ab14fc50949af89c50f106f52952afd7a960c0352ed743d0a71c635805ecf4059097e071755254cf49d5b858c99958a8912bee862380dd44e90d"
        );
        assert!(signed.verify_signature().is_ok());
    }

    #[test]
    fn invalid_base_declaration_is_not_trusted() {
        let mut invalid_base = declaration();
        invalid_base.declaration.platform.clear();
        let evidence = SignedPlatformPerformanceEvidence::sign(evidence(&invalid_base), &key());
        assert_eq!(
            evidence.verify_for(&invalid_base),
            Err(PerformanceEvidenceRefusal::InvalidBaseDeclaration)
        );
    }

    proptest::proptest! {
        #[test]
        fn signature_binds_sampled_update_throughput_bounds(rate in 1_u64..u64::MAX) {
            let declaration = declaration();
            let mut value = evidence(&declaration);
            value.minimum_updates_per_second = rate;
            let signed = SignedPlatformPerformanceEvidence::sign(value, &key());
            let mut changed = signed;
            changed.evidence.minimum_updates_per_second = if rate == 1 { 2 } else { rate - 1 };
            proptest::prop_assert_eq!(
                changed.verify_for(&declaration),
                Err(PerformanceEvidenceRefusal::BadSignature)
            );
        }
    }
}
