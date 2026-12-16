//! Deterministic entity-iteration/query fixture and signed performance sampler.
//!
//! The fixture describes its component access profile explicitly. Its digest
//! names the initial entity state, the update algorithm version, and the fixed
//! query/access shape; the measured throughput is tied to that digest and to a
//! caller-supplied host profile.

use std::hint::black_box;
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use sha2::{Digest as _, Sha256};

use crate::platform_declaration::SignedPlatformDeclaration;
use crate::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceEvidenceRefusal, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence,
};

/// Stable identity of this deterministic ECS-style workload.
pub const ECS_WORKLOAD_FIXTURE_ID: &str = "entity-iteration-query";

/// Version of the fixture's entity initialization and update algorithm.
pub const ECS_WORKLOAD_FIXTURE_VERSION: &str = "1";

const FIXTURE_DOMAIN: &[u8] = b"id.ecs-workload-fixture.v1";
const QUERY_PROFILE: [&str; 2] = ["position.iter", "velocity.read"];
const COMPONENT_ACCESS: [&str; 2] = ["position:write", "velocity:read"];

/// A deterministic fixture that iterates position and velocity components.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcsWorkloadFixture {
    entity_count: u64,
    updates_per_batch: u64,
}

impl EcsWorkloadFixture {
    /// Create the fixture with a fixed entity count and update steps per batch.
    ///
    /// # Errors
    ///
    /// Returns [`PerformanceFixtureError::ZeroWork`] when either count is zero,
    /// or [`PerformanceFixtureError::WorkCountOverflow`] when their product does
    /// not fit in `u64`.
    pub fn new(entity_count: u64, updates_per_batch: u64) -> Result<Self, PerformanceFixtureError> {
        if entity_count == 0 || updates_per_batch == 0 {
            return Err(PerformanceFixtureError::ZeroWork);
        }
        let max_position = entity_count
            .checked_add(
                updates_per_batch
                    .checked_mul(17)
                    .ok_or(PerformanceFixtureError::WorkCountOverflow)?,
            )
            .ok_or(PerformanceFixtureError::WorkCountOverflow)?;
        if max_position > i64::MAX as u64 {
            return Err(PerformanceFixtureError::WorkCountOverflow);
        }
        entity_count
            .checked_mul(updates_per_batch)
            .ok_or(PerformanceFixtureError::WorkCountOverflow)?;
        usize::try_from(entity_count).map_err(|_| PerformanceFixtureError::WorkCountOverflow)?;
        Ok(Self {
            entity_count,
            updates_per_batch,
        })
    }

    /// Number of entities in one batch.
    #[must_use]
    pub const fn entity_count(&self) -> u64 {
        self.entity_count
    }

    /// Number of update iterations in one batch.
    #[must_use]
    pub const fn updates_per_batch(&self) -> u64 {
        self.updates_per_batch
    }

    /// Total component updates in one batch.
    #[must_use]
    pub const fn update_operations_per_batch(&self) -> u64 {
        self.entity_count * self.updates_per_batch
    }

    /// Stable SHA-256 digest of the fixture definition and access profile.
    #[must_use]
    pub fn digest(&self) -> String {
        let mut bytes = Vec::new();
        append_bytes(&mut bytes, FIXTURE_DOMAIN);
        append_string(&mut bytes, ECS_WORKLOAD_FIXTURE_ID);
        append_string(&mut bytes, ECS_WORKLOAD_FIXTURE_VERSION);
        bytes.extend_from_slice(&self.entity_count.to_be_bytes());
        bytes.extend_from_slice(&self.updates_per_batch.to_be_bytes());
        append_strings(&mut bytes, &QUERY_PROFILE);
        append_strings(&mut bytes, &COMPONENT_ACCESS);
        let mut hash = Sha256::new();
        hash.update(bytes);
        to_hex(&hash.finalize())
    }

    /// One deterministic query/update batch; returns a checksum so the work
    /// remains observable to the optimizer and to fixture tests.
    ///
    /// # Errors
    ///
    /// Returns [`PerformanceFixtureError::AllocationFailed`] when the entity
    /// array cannot be reserved, or [`PerformanceFixtureError::StateOverflow`]
    /// when a component update exceeds the fixture's integer state bounds.
    pub fn run_batch(&self) -> Result<u64, PerformanceFixtureError> {
        let capacity = usize::try_from(self.entity_count)
            .map_err(|_| PerformanceFixtureError::WorkCountOverflow)?;
        let mut entities = Vec::new();
        entities
            .try_reserve_exact(capacity)
            .map_err(|_| PerformanceFixtureError::AllocationFailed)?;
        for id in 0..self.entity_count {
            let id = i64::try_from(id).map_err(|_| PerformanceFixtureError::StateOverflow)?;
            entities.push(EntityState {
                position: id,
                velocity: id.rem_euclid(17) + 1,
            });
        }

        for _ in 0..self.updates_per_batch {
            for entity in &mut entities {
                entity.position = entity
                    .position
                    .checked_add(entity.velocity)
                    .ok_or(PerformanceFixtureError::StateOverflow)?;
            }
        }

        entities.iter().try_fold(0_u64, |sum, entity| {
            let position = u64::try_from(entity.position)
                .map_err(|_| PerformanceFixtureError::StateOverflow)?;
            Ok(sum.wrapping_add(position))
        })
    }

    /// Measure repeated fixture windows and sign their lowest observed update
    /// throughput as platform evidence. Each window runs this same deterministic
    /// batch until at least `measurement_window` has elapsed.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid sample/window/profile inputs, invalid base
    /// declarations, fixture failures, or a signed evidence record that fails
    /// the evidence verifier.
    pub fn measure_signed_evidence(
        &self,
        declaration: &SignedPlatformDeclaration,
        key: &SigningKey,
        guest: &GuestRuntimeProfile,
        host: &HostProfile,
        sample_count: u32,
        measurement_window: Duration,
    ) -> Result<SignedPlatformPerformanceEvidence, PerformanceFixtureError> {
        declaration
            .verify_and_validate(None)
            .map_err(|_| PerformanceFixtureError::InvalidBaseDeclaration)?;
        if sample_count == 0 {
            return Err(PerformanceFixtureError::ZeroSamples);
        }
        let measurement_window_ms = u64::try_from(measurement_window.as_millis())
            .map_err(|_| PerformanceFixtureError::WindowOverflow)?;
        if measurement_window_ms == 0 {
            return Err(PerformanceFixtureError::WindowTooShort);
        }
        validate_text("guest", &guest.guest)?;
        validate_text("guest_version", &guest.guest_version)?;
        validate_text("runtime", &guest.runtime)?;
        validate_text("runtime_version", &guest.runtime_version)?;
        validate_text("host_profile", &host.name)?;
        validate_text("cpu_model", &host.cpu_model)?;
        validate_text("os_release", &host.os_release)?;
        if host.cpu_cores == 0 || host.memory_bytes == 0 {
            return Err(PerformanceFixtureError::InvalidHostProfile);
        }

        let operations_per_batch = self.update_operations_per_batch();
        let mut minimum_updates_per_second = u64::MAX;
        for _ in 0..sample_count {
            let start = Instant::now();
            let mut operations = 0_u128;
            let mut checksum = 0_u64;
            loop {
                checksum = checksum.wrapping_add(black_box(self.run_batch()?));
                operations = operations
                    .checked_add(u128::from(operations_per_batch))
                    .ok_or(PerformanceFixtureError::WorkCountOverflow)?;
                if start.elapsed() >= measurement_window {
                    break;
                }
            }
            black_box(checksum);
            let elapsed_nanos = start.elapsed().as_nanos();
            if elapsed_nanos == 0 {
                return Err(PerformanceFixtureError::EmptyMeasurement);
            }
            let rate = operations
                .checked_mul(1_000_000_000)
                .ok_or(PerformanceFixtureError::WorkCountOverflow)?
                / elapsed_nanos;
            let rate =
                u64::try_from(rate).map_err(|_| PerformanceFixtureError::WorkCountOverflow)?;
            minimum_updates_per_second = minimum_updates_per_second.min(rate);
        }

        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: declaration.declaration.digest(),
            guest: guest.guest.clone(),
            guest_version: guest.guest_version.clone(),
            runtime: guest.runtime.clone(),
            runtime_version: guest.runtime_version.clone(),
            fixture: ECS_WORKLOAD_FIXTURE_ID.to_string(),
            fixture_version: ECS_WORKLOAD_FIXTURE_VERSION.to_string(),
            fixture_digest: self.digest(),
            entity_count: self.entity_count,
            update_count: operations_per_batch,
            query_profile: QUERY_PROFILE
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            component_access: COMPONENT_ACCESS
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            host_profile: host.name.clone(),
            cpu_model: host.cpu_model.clone(),
            cpu_cores: host.cpu_cores,
            memory_bytes: host.memory_bytes,
            os_release: host.os_release.clone(),
            minimum_updates_per_second,
            sample_count,
            measurement_window_ms,
        };
        let signed = SignedPlatformPerformanceEvidence::sign(evidence, key);
        signed
            .verify_for(declaration)
            .map_err(PerformanceFixtureError::InvalidEvidence)?;
        Ok(signed)
    }
}

#[derive(Clone, Copy, Debug)]
struct EntityState {
    position: i64,
    velocity: i64,
}

/// Guest/runtime identity pinned to the workload measurement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestRuntimeProfile {
    /// Guest package or application identity.
    pub guest: String,
    /// Exact guest version or content digest.
    pub guest_version: String,
    /// Runtime name.
    pub runtime: String,
    /// Exact runtime version.
    pub runtime_version: String,
}

/// Hardware and operating-system profile for one measurement host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostProfile {
    /// Stable profile name recorded in the evidence.
    pub name: String,
    /// CPU model reported for the host.
    pub cpu_model: String,
    /// CPU cores made available to the run.
    pub cpu_cores: u32,
    /// Memory available to the run in bytes.
    pub memory_bytes: u64,
    /// Operating-system name and release.
    pub os_release: String,
}

/// Why a workload fixture could not produce evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceFixtureError {
    /// Entity or update count was zero.
    ZeroWork,
    /// A count, operation product, or rate exceeded its integer bound.
    WorkCountOverflow,
    /// The entity array could not be reserved.
    AllocationFailed,
    /// A deterministic component update exceeded its integer state bound.
    StateOverflow,
    /// No measurement samples were requested.
    ZeroSamples,
    /// The measurement window could not fit in milliseconds.
    WindowOverflow,
    /// Measurement window was less than one millisecond.
    WindowTooShort,
    /// A host profile had zero cores or memory.
    InvalidHostProfile,
    /// The signed base declaration did not validate.
    InvalidBaseDeclaration,
    /// Measured evidence did not pass its own verifier.
    InvalidEvidence(PerformanceEvidenceRefusal),
    /// A measurement produced no elapsed time.
    EmptyMeasurement,
}

fn validate_text(field: &'static str, value: &str) -> Result<(), PerformanceFixtureError> {
    if value.trim().is_empty() {
        return Err(PerformanceFixtureError::InvalidEvidence(
            PerformanceEvidenceRefusal::InvalidField(field),
        ));
    }
    Ok(())
}

fn append_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

fn append_string(out: &mut Vec<u8>, value: &str) {
    append_bytes(out, value.as_bytes());
}

fn append_strings(out: &mut Vec<u8>, values: &[&str]) {
    let len = u32::try_from(values.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    for value in values {
        append_string(out, value);
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;
    use crate::declaration::ProviderIdentity;
    use crate::platform_declaration::gemini_platform_declaration;
    use crate::platform_performance::{PerformanceEvidenceStatus, classify_performance_evidence};

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[11_u8; 32])
    }

    fn declaration() -> SignedPlatformDeclaration {
        SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key().verifying_key()),
                2,
                1_700_000_001,
            ),
            &key(),
        )
    }

    fn guest() -> GuestRuntimeProfile {
        GuestRuntimeProfile {
            guest: "ecs-fixture-guest".to_string(),
            guest_version: "sha256:fixture-guest-v1".to_string(),
            runtime: "ecs-reference-runtime".to_string(),
            runtime_version: "1.0.0".to_string(),
        }
    }

    fn host() -> HostProfile {
        HostProfile {
            name: "fleet-linux-fixture".to_string(),
            cpu_model: "reference CPU".to_string(),
            cpu_cores: 4,
            memory_bytes: 8 * 1024 * 1024 * 1024,
            os_release: "linux-6.1".to_string(),
        }
    }

    #[test]
    fn fixture_digest_and_batch_checksum_are_stable_for_same_inputs() {
        let left = EcsWorkloadFixture::new(32, 64).expect("fixture counts are nonzero");
        let right = EcsWorkloadFixture::new(32, 64).expect("fixture counts are nonzero");
        assert_eq!(left.digest(), right.digest());
        assert_eq!(left.run_batch(), right.run_batch());
    }

    #[test]
    fn repeated_samples_emit_verifiable_signed_evidence() {
        let fixture = EcsWorkloadFixture::new(32, 64).expect("fixture counts are nonzero");
        let declaration = declaration();
        let signed = fixture
            .measure_signed_evidence(
                &declaration,
                &key(),
                &guest(),
                &host(),
                2,
                Duration::from_millis(2),
            )
            .expect("fixture measurement produces valid signed evidence");
        assert!(signed.verify_for(&declaration).is_ok());
        assert_eq!(signed.evidence.fixture_digest, fixture.digest());
        assert_eq!(signed.evidence.sample_count, 2);
        assert_eq!(signed.evidence.entity_count, 32);
        assert_eq!(signed.evidence.update_count, 32 * 64);
        assert_eq!(signed.evidence.host_profile, "fleet-linux-fixture");
        assert!(signed.evidence.minimum_updates_per_second > 0);
    }

    #[test]
    fn unobserved_access_profile_does_not_claim_a_performance_class() {
        let declaration = declaration();
        assert_eq!(
            classify_performance_evidence(&declaration, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
    }

    proptest::proptest! {
        #[test]
        fn fixture_digest_binds_entity_and_update_counts(
            entities in 1_u64..10_000,
            updates in 1_u64..10_000
        ) {
            let fixture = EcsWorkloadFixture::new(entities, updates)
                .expect("generated fixture counts fit the operation bound");
            let same = EcsWorkloadFixture::new(entities, updates)
                .expect("same generated fixture counts remain valid");
            proptest::prop_assert_eq!(fixture.digest(), same.digest());
            proptest::prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);
        }
    }
}
