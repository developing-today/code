//! Replay retained demonstration measurements without benchmarking this host.
#![allow(clippy::expect_used)]

use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PlatformDeclaration, SignedPlatformDeclaration};
use id_caps::platform_performance::{
    PerformanceBudgetStatus, PerformanceEvidenceRefusal, PerformanceLimitDimension,
    PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
};
use id_caps::preflight::{DeclaredSide, ScannedSide, preflight_with_update_budget};
use serde::de::DeserializeOwned;
use serde_json::Value;

const LAPTOP: &str = include_str!(
    "../../../book/design/platform-performance-evidence/fleet-laptop-amd-ryzen-7-7840u.json"
);
const ACTIONS: &str = include_str!(
    "../../../book/design/platform-performance-evidence/fleet-actions-linux-x86_64.json"
);
const SHARED_BUDGET: u64 = 70_000_000;

fn field<T: DeserializeOwned>(object: &Value, name: &str) -> T {
    let value = object.get(name).expect("retained fixture field");
    serde_json::from_value(value.clone()).expect(name)
}

fn hex_field<const N: usize>(object: &Value, name: &str) -> [u8; N] {
    let raw: String = field(object, name);
    assert_eq!(raw.len(), N * 2, "{name}");
    assert!(raw.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
    std::array::from_fn(|i| u8::from_str_radix(&raw[i * 2..i * 2 + 2], 16).expect("checked hex"))
}

fn replay(raw: &str) -> (SignedPlatformDeclaration, SignedPlatformPerformanceEvidence) {
    let row: Value = serde_json::from_str(raw).expect("retained measurement JSON");
    let platform = &row["platform_declaration"];
    let declaration = SignedPlatformDeclaration {
        declaration: PlatformDeclaration {
            format_version: field(platform, "format_version"),
            platform: field(platform, "platform"),
            identity: ProviderIdentity(hex_field(platform, "identity_public_key_hex")),
            epoch: field(platform, "epoch"),
            version: ContractVersion {
                major: field(&platform["version"], "major"),
                minor: field(&platform["version"], "minor"),
            },
            issued_at: field(platform, "issued_at"),
            expires_at: field(platform, "expires_at"),
            components: field(platform, "components"),
            offered_capabilities: field(platform, "offered_capabilities"),
            reserved_extensions: field(platform, "reserved_extensions"),
        },
        signature: hex_field(platform, "signature_hex"),
    };
    let evidence = SignedPlatformPerformanceEvidence {
        evidence: PlatformPerformanceEvidence {
            format_version: field(&row, "evidence_format_version"),
            base_declaration_digest: field(&row, "base_declaration_digest"),
            guest: field(&row, "guest"),
            guest_version: field(&row, "guest_version"),
            runtime: field(&row, "runtime"),
            runtime_version: field(&row, "runtime_version"),
            fixture: field(&row, "fixture"),
            fixture_version: field(&row, "fixture_version"),
            fixture_digest: field(&row, "fixture_digest"),
            entity_count: field(&row, "entity_count"),
            update_count: field(&row, "update_count"),
            query_profile: field(&row, "query_profile"),
            component_access: field(&row, "component_access"),
            host_profile: field(&row, "host_profile"),
            cpu_model: field(&row, "cpu_model"),
            cpu_cores: field(&row, "cpu_cores"),
            memory_bytes: field(&row, "memory_bytes"),
            os_release: field(&row, "os_release"),
            minimum_updates_per_second: field(&row, "minimum_updates_per_second"),
            sample_count: field(&row, "sample_count"),
            measurement_window_ms: field(&row, "measurement_window_ms"),
        },
        signature: hex_field(&row, "evidence_signature_hex"),
    };
    assert_eq!(
        declaration.declaration.digest(),
        field::<String>(&row, "platform_declaration_v1_digest")
    );
    (declaration, evidence)
}

#[test]
fn retained_profiles_distinguish_one_update_budget() {
    let (laptop, laptop_evidence) = replay(LAPTOP);
    let (actions, actions_evidence) = replay(ACTIONS);
    assert_eq!(laptop.declaration, actions.declaration);
    assert_eq!(
        laptop_evidence.evidence.fixture_digest,
        actions_evidence.evidence.fixture_digest,
    );
    assert_eq!(
        laptop_evidence.evidence.guest_version,
        actions_evidence.evidence.guest_version,
    );

    let assess = |declaration: &SignedPlatformDeclaration,
                  evidence: &SignedPlatformPerformanceEvidence,
                  host: &str| {
        preflight_with_update_budget(
            &DeclaredSide::default(),
            &ScannedSide {
                capabilities: Default::default(),
                certified: true,
            },
            declaration,
            Some(evidence),
            host,
            SHARED_BUDGET,
        )
    };
    let laptop = assess(&laptop, &laptop_evidence, "fleet-laptop-amd-ryzen-7-7840u");
    let actions = assess(&actions, &actions_evidence, "fleet-actions-linux-x86_64");

    assert!(laptop.functional_compatible());
    assert!(actions.functional_compatible());
    assert!(!laptop.passes());
    assert!(actions.passes());
    assert_eq!(
        laptop.performance,
        PerformanceBudgetStatus::BelowBudget {
            required_updates_per_second: SHARED_BUDGET,
            observed_updates_per_second: 54_329_091,
            limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
        }
    );
    assert_eq!(
        actions.performance,
        PerformanceBudgetStatus::MeetsBudget {
            required_updates_per_second: SHARED_BUDGET,
            observed_updates_per_second: 88_197_207,
        }
    );
}

#[test]
fn original_signed_profiles_cannot_substitute_for_one_another() {
    let (laptop, laptop_evidence) = replay(LAPTOP);
    let (actions, actions_evidence) = replay(ACTIONS);
    let laptop_host = &laptop_evidence.evidence.host_profile;
    let actions_host = &actions_evidence.evidence.host_profile;
    assert_ne!(laptop_host, actions_host);

    for (declaration, evidence, expected, observed) in [
        (&laptop, &actions_evidence, laptop_host, actions_host),
        (&actions, &laptop_evidence, actions_host, laptop_host),
    ] {
        // A valid signature over a different host's observations must never
        // satisfy this host, even when both fixtures share the same base.
        let check = |measurement| {
            preflight_with_update_budget(
                &DeclaredSide::default(),
                &ScannedSide {
                    capabilities: Default::default(),
                    certified: true,
                },
                declaration,
                measurement,
                expected,
                SHARED_BUDGET,
            )
        };
        let wrong_host = check(Some(evidence));
        assert!(wrong_host.functional_compatible());
        assert!(!wrong_host.passes());
        assert_eq!(
            wrong_host.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: expected.clone(),
                observed: observed.clone(),
            },)
        );
        let missing = check(None);
        assert!(missing.functional_compatible());
        assert!(!missing.passes());
        assert_eq!(missing.performance, PerformanceBudgetStatus::Unknown);
    }
}
