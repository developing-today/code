//! Separately signed, measured performance evidence bound to a platform
//! declaration without changing that declaration's canonical v1 bytes.

use ed25519_dalek::{Signer as _, SigningKey};

use crate::declaration::ProviderIdentity;
use crate::platform_declaration::PlatformDeclaration;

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
    /// Ordered query profile exercised by the fixture.
    pub query_profile: Vec<String>,
    /// Ordered component access profile observed by the fixture.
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
        Self { evidence, signature }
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
    /// The signature does not verify against the platform identity.
    BadSignature,
}

/// Classify evidence. This failing-first stub reports absent and present evidence
/// as unknown until signature, version, and declaration binding checks are added.
pub fn classify_performance_evidence<'a>(
    _declaration: &PlatformDeclaration,
    evidence: Option<&'a SignedPlatformPerformanceEvidence>,
) -> Result<PerformanceEvidenceStatus<'a>, PerformanceEvidenceRefusal> {
    let _ = evidence;
    Ok(PerformanceEvidenceStatus::Unknown)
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
    use crate::platform_declaration::gemini_platform_declaration;
    use ed25519_dalek::SigningKey;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn declaration() -> PlatformDeclaration {
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key().verifying_key()),
            1,
            1_700_000_000,
        )
    }

    fn evidence(declaration: &PlatformDeclaration) -> PlatformPerformanceEvidence {
        PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: declaration.digest(),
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
}
