//! Reproducible, explicitly demo-signed profile measurement for the #21853 fixture.
//! The fixed signing seed is public and MUST NOT be used as a production identity.

use std::time::Duration;

use anyhow::{Context, bail};
use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::PerformanceBudgetStatus;
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture, GuestRuntimeProfile,
    HostProfile,
};
use id_caps::preflight::{DeclaredSide, ScannedSide, preflight_with_update_budget};
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let (profile, sample_count, window_ms, entity_count, updates_per_batch, required_rate) =
        parse_args()?;
    let (host, memory_source) = observed_host(profile)?;

    // Demonstration key intentionally public in source, only for reproducible examples.
    let key = SigningKey::from_bytes(&[0x52; 32]);
    let declaration = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_001,
        ),
        &key,
    );
    let fixture = EcsWorkloadFixture::new(entity_count, updates_per_batch)
        .map_err(|error| anyhow::anyhow!("fixture setup failed: {error:?}"))?;
    let rustc_version = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .context("read runtime compiler version")?;
    if !rustc_version.status.success() {
        bail!("rustc --version failed");
    }
    let rustc_version = String::from_utf8(rustc_version.stdout)?.trim().to_owned();
    let guest = GuestRuntimeProfile {
        guest: "id-caps-entity-iteration-query".to_owned(),
        guest_version: env!("CARGO_PKG_VERSION").to_owned(),
        runtime: "rust-native".to_owned(),
        runtime_version: rustc_version,
    };
    let evidence = fixture
        .measure_signed_evidence(
            &declaration,
            &key,
            &guest,
            &host,
            sample_count,
            Duration::from_millis(window_ms),
        )
        .map_err(|error| anyhow::anyhow!("measurement failed: {error:?}"))?;
    evidence
        .verify_for(&declaration)
        .map_err(|error| anyhow::anyhow!("measured sidecar verification failed: {error:?}"))?;
    let assessment = preflight_with_update_budget(
        &DeclaredSide::default(),
        &ScannedSide {
            capabilities: Default::default(),
            certified: true,
        },
        &declaration,
        Some(&evidence),
        &host.name,
        required_rate,
    );
    if !matches!(
        assessment.performance,
        PerformanceBudgetStatus::MeetsBudget { .. }
    ) {
        bail!(
            "budget-aware preflight did not meet requested rate: {:?}",
            assessment.performance
        );
    }
    let signature = evidence
        .signature
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let declaration_signature = declaration
        .signature
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "identity_kind": "PUBLIC_DEMO_ONLY_NOT_PRODUCTION",
            "platform": "gemini",
            "platform_declaration": {
                "format_version": declaration.declaration.format_version,
                "platform": declaration.declaration.platform,
                "identity_public_key_hex": declaration.declaration.identity.to_hex(),
                "epoch": declaration.declaration.epoch,
                "version": {
                    "major": declaration.declaration.version.major,
                    "minor": declaration.declaration.version.minor
                },
                "issued_at": declaration.declaration.issued_at,
                "expires_at": declaration.declaration.expires_at,
                "components": declaration.declaration.components,
                "offered_capabilities": declaration.declaration.offered_capabilities,
                "reserved_extensions": declaration.declaration.reserved_extensions,
                "signature_hex": declaration_signature
            },
            "platform_declaration_v1_digest": declaration.declaration.digest(),
            "platform_identity_public_key_hex": declaration.declaration.identity.to_hex(),
            "platform_declaration_signature_hex": declaration_signature,
            "evidence_format_version": evidence.evidence.format_version,
            "base_declaration_digest": evidence.evidence.base_declaration_digest,
            "fixture": ECS_WORKLOAD_FIXTURE_ID,
            "fixture_version": ECS_WORKLOAD_FIXTURE_VERSION,
            "fixture_digest": evidence.evidence.fixture_digest,
            "query_profile": ["position.iter", "velocity.read"],
            "component_access": ["position:write", "velocity:read"],
            "entity_count": evidence.evidence.entity_count,
            "updates_per_batch": updates_per_batch,
            "update_count": evidence.evidence.update_count,
            "sample_count": evidence.evidence.sample_count,
            "measurement_window_ms": evidence.evidence.measurement_window_ms,
            "minimum_updates_per_second": evidence.evidence.minimum_updates_per_second,
            "guest": guest.guest,
            "guest_version": guest.guest_version,
            "runtime": guest.runtime,
            "runtime_version": guest.runtime_version,
            "host_profile": evidence.evidence.host_profile,
            "cpu_model": evidence.evidence.cpu_model,
            "cpu_cores": evidence.evidence.cpu_cores,
            "memory_bytes": evidence.evidence.memory_bytes,
            "memory_source": memory_source,
            "os_release": evidence.evidence.os_release,
            "evidence_signature_hex": signature,
            "preflight": "verified exact declaration and requested host; budget meets",
            "required_updates_per_second": required_rate,
            "functional_compatible": assessment.functional_compatible(),
        }))?
    );
    Ok(())
}

fn parse_args() -> anyhow::Result<(String, u32, u64, u64, u64, u64)> {
    let mut args = std::env::args().skip(1);
    let mut profile = None;
    let mut samples = None;
    let mut window_ms = None;
    let mut entities = None;
    let mut updates = None;
    let mut budget = None;
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--profile" if profile.is_none() => profile = Some(value),
            "--samples" if samples.is_none() => samples = Some(value.parse()?),
            "--window-ms" if window_ms.is_none() => window_ms = Some(value.parse()?),
            "--entities" if entities.is_none() => entities = Some(value.parse()?),
            "--updates" if updates.is_none() => updates = Some(value.parse()?),
            "--budget" if budget.is_none() => budget = Some(value.parse()?),
            _ => bail!("unknown or duplicate argument: {flag}"),
        }
    }
    let values = (
        profile.context("--profile is required")?,
        samples.context("--samples is required")?,
        window_ms.context("--window-ms is required")?,
        entities.context("--entities is required")?,
        updates.context("--updates is required")?,
        budget.context("--budget is required")?,
    );
    if values.0.trim().is_empty()
        || values.1 == 0
        || values.1 > 20
        || values.2 == 0
        || values.2 > 1000
        || values.3 == 0
        || values.4 == 0
        || values.5 == 0
    {
        bail!("profile nonempty; samples 1..=20, window-ms 1..=1000, counts and budget positive");
    }
    Ok(values)
}

fn observed_host(name: String) -> anyhow::Result<(HostProfile, &'static str)> {
    let cpu_model = std::fs::read_to_string("/proc/cpuinfo")?
        .lines()
        .find_map(|line| {
            line.strip_prefix("model name\t: ")
                .or_else(|| line.strip_prefix("Hardware\t: "))
        })
        .unwrap_or("CPU model unavailable")
        .trim()
        .to_owned();
    let os_release = std::fs::read_to_string("/etc/os-release")?
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux release unavailable")
        .trim_matches('"')
        .to_owned();
    let cores = std::thread::available_parallelism()?.get();
    let host_mem = std::fs::read_to_string("/proc/meminfo")?
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemTotal:")
                .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
        })
        .context("MemTotal missing from /proc/meminfo")?
        .checked_mul(1024)
        .context("memory byte count overflow")?;
    let (memory_bytes, memory_source) = match std::fs::read_to_string("/sys/fs/cgroup/memory.max") {
        Ok(limit) if limit.trim() != "max" => (
            limit
                .trim()
                .parse::<u64>()
                .context("invalid cgroup memory.max")?,
            "cgroup-v2-memory.max",
        ),
        _ => (host_mem, "proc-meminfo-MemTotal"),
    };
    Ok((
        HostProfile {
            name,
            cpu_model,
            cpu_cores: u32::try_from(cores).context("available CPU count exceeds u32")?,
            memory_bytes,
            os_release,
        },
        memory_source,
    ))
}
