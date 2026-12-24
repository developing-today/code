#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `conformance_kit`,
//! `factory_discreetness`, and `creation_cap` (run `20261223-034941z`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    NameError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `run_core_conformance_kit` produces deterministic totals and suite
    /// partitions across arbitrary operator keys and epochs.
    #[test]
    fn conformance_kit_report_totals_and_suite_partition_invariants(
        key_bytes in any::<[u8; 32]>(),
        epoch in 1u64..1_000,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = roc_world_platform_declaration(id, epoch, issued_at);

        let r1 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        let r2 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);

        prop_assert_eq!(r1.total, r2.total);
        prop_assert_eq!(r1.passed, r2.passed);
        prop_assert_eq!(r1.failed, r2.failed);
        prop_assert_eq!(r1.total, r1.passed + r1.failed);
        prop_assert_eq!(r1.all_passed(), r1.failed == 0);

        let suite_sum = r1.by_suite(ConformanceSuite::C1CapabilityHonesty).len()
            + r1.by_suite(ConformanceSuite::C3SpecializationHonesty).len()
            + r1.by_suite(ConformanceSuite::C4PreflightExpressionOracle).len()
            + r1.by_suite(ConformanceSuite::DeclarationMatrix).len();
        prop_assert_eq!(suite_sum, r1.total);
    }

    /// `factory_discreetness` fails closed on uncertified scans and
    /// `sense_key_projection` admits pure/ambient-read partitions while refusing
    /// any impure capability.
    #[test]
    fn factory_discreetness_sense_key_and_uncertified_refusal(
        pure_cap in "[a-z]{3,8}\\.[a-z]{3,8}",
        ambient_cap in "[a-z]{3,8}\\.[a-z]{3,8}",
        impure_cap in "[a-z]{3,8}\\.[a-z]{3,8}",
    ) {
        let declared = BTreeSet::new();
        let uncertified = UsedCaps::new(BTreeSet::new(), false, BTreeSet::from(["main".to_owned()]), false, BTreeSet::new()).unwrap();
        prop_assert_eq!(
            verify_factory_discreetness(&uncertified, &declared),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        let mut pure = BTreeSet::new();
        pure.insert(pure_cap.clone());
        let mut ambient_reads = BTreeSet::new();
        ambient_reads.insert(ambient_cap.clone());

        let clean_part = PurityPartition {
            used_pure: pure.clone(),
            used_impure: ambient_reads.clone(),
            impurities: ambient_reads
                .iter()
                .map(|name| (name.clone(), ImpurityKind::AmbientRead))
                .collect(),
            certified: false,
            certified_pure: false,
            derived_level: PurityLevel::L1Pure,
        };
        let proj = sense_key_projection(&clean_part).unwrap();
        prop_assert!(proj.read_only.contains(&pure_cap));
        prop_assert!(proj.read_only.contains(&ambient_cap));

        let mut impure = BTreeMap::new();
        impure.insert(impure_cap.clone(), ImpurityKind::ExternalIo);
        let dirty_part = PurityPartition {
            used_pure: pure,
            used_impure: impure.keys().cloned().collect(),
            impurities: impure,
            certified: false,
            certified_pure: false,
            derived_level: PurityLevel::L1Pure,
        };
        let err = sense_key_projection(&dirty_part).unwrap_err();
        prop_assert_eq!(err.capability, impure_cap);
        prop_assert_eq!(err.kind, ImpurityKind::ExternalIo);
    }

    /// `CreationCap` issuance, attenuation narrowing, and `CreationLedger`
    /// quota/expiry/namespace accounting uphold strict fail-closed invariants.
    #[test]
    fn creation_cap_issuance_attenuation_and_ledger_accounting(
        ns_seg in "[a-z][a-z0-9-]{1,12}",
        kind_seg in "[a-z][a-z0-9-]{1,12}",
        quota in 1u64..8,
        expires_at in 1_000u64..10_000,
        nonce in any::<u64>(),
        bad_bits in 4u8..=255u8,
    ) {
        prop_assert_eq!(CreationRights::from_bits(bad_bits), None);
        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        prop_assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
        prop_assert!(Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)).is_err());
        prop_assert!(ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)).is_err());

        let ns = Namespace::new(&ns_seg).unwrap();
        let kind = ObjectKind::new(&kind_seg).unwrap();
        let mut kinds = BTreeSet::new();
        kinds.insert(kind.clone());

        // Issuing with empty holder or NONE rights fails closed.
        let bad_grant = CreationGrant {
            holder: String::new(),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights: CreationRights::OBJECTS,
            quota,
            expires_at,
            nonce,
        };
        prop_assert_eq!(CreationCap::issue(bad_grant), Err(IssueError::EmptyHolder));

        let cap = CreationCap::issue(CreationGrant {
            holder: "app-holder".to_owned(),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights: CreationRights::OBJECTS,
            quota,
            expires_at,
            nonce,
        })
        .unwrap();

        // Attempting to widen quota or request unheld LINKS right fails.
        prop_assert_eq!(
            cap.attenuate(&Attenuation {
                kinds: None,
                rights: None,
                quota: Some(quota + 1),
                expires_at: None,
            }),
            Err(AttenuateError::LargerQuota {
                held: quota,
                requested: quota + 1,
            })
        );
        prop_assert_eq!(
            cap.attenuate(&Attenuation {
                kinds: None,
                rights: Some(CreationRights::ALL),
                quota: None,
                expires_at: None,
            }),
            Err(AttenuateError::RightsNotHeld {
                held: CreationRights::OBJECTS,
                requested: CreationRights::ALL,
            })
        );

        let mut ledger = CreationLedger::new();
        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "msg-1".to_owned(),
            },
        };

        // Expired request fails without consuming quota.
        prop_assert!(matches!(
            ledger.authorize(&cap, &req, expires_at),
            Err(CreationDenial::Expired { .. })
        ), "expected CreationDenial");
        prop_assert_eq!(ledger.used(&cap.grant), 0);

        // Consume full quota, then verify exhaustion event is recorded.
        for seq in 1..=quota {
            let prov = ledger.authorize(&cap, &req, expires_at - 1).unwrap();
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(ledger.used(&cap.grant), seq);
        }
        prop_assert!(ledger.authorize(&cap, &req, expires_at - 1).is_err());
        prop_assert_eq!(ledger.used(&cap.grant), quota);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
