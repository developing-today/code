#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `factory_discreetness`, `creation_cap`,
//! and `surface_host`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, Namespace, ObjectKind, SourceEvent,
};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::used_caps::UsedCaps;
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn creation_cap_attenuation_and_ledger_quota_enforcement(
        quota in 1u64..8,
        sub_quota in 1u64..8,
        expires_at in 100u64..10_000,
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("world.items").unwrap();
        let kind = ObjectKind::new("note").unwrap();
        let kinds: BTreeSet<ObjectKind> = [kind.clone()].into_iter().collect();

        let root = CreationCap::issue(CreationGrant {
            holder: "agent-a".to_owned(),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        })
        .unwrap();

        let attenuated = root.attenuate(&Attenuation {
            kinds: Some(kinds),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(sub_quota),
            expires_at: Some(expires_at - 1),
        });

        if sub_quota <= quota {
            let child = attenuated.unwrap();
            prop_assert!(child.quota <= root.quota);
            prop_assert!(child.expires_at <= root.expires_at);
            prop_assert!(root.rights.contains(child.rights));

            let mut ledger = CreationLedger::new();
            let req = CreationRequest {
                namespace: ns,
                kind,
                act: CreationAct::Object,
                source: SourceEvent::Fetch {
                    url: "https://example.com".to_owned(),
                    capture: [0u8; 32],
                },
            };
            for seq in 0..sub_quota {
                let prov = ledger.authorize(&child, &req, 50 + seq).unwrap();
                prop_assert_eq!(prov.sequence, seq + 1);
                prop_assert_eq!(prov.digest(), prov.digest());
            }
            let denied = ledger.authorize(&child, &req, 50 + sub_quota).unwrap_err();
            prop_assert!(matches!(denied, CreationDenial::QuotaExhausted { .. }), "expected QuotaExhausted");
            prop_assert_eq!(ledger.used(&child.grant), sub_quota);
            prop_assert!(!ledger.exhaustion_events().is_empty());
        } else {
            prop_assert!(attenuated.is_err());
        }
    }

    #[test]
    fn factory_discreetness_and_sense_key_projection_fail_closed_on_impure_or_undeclared(
        include_http in any::<bool>(),
        declare_all in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let mut used_set = BTreeSet::new();
        if include_http {
            used_set.insert("http.fetch".to_owned());
        }
        // Contract #25003: certified records are sealed by the analyzer;
        // the public constructor refuses certified = true. The certified
        // branch therefore asserts the refusal; the uncertified branch
        // exercises the discreetness verdicts below.
        if certified {
            prop_assert!(UsedCaps::new(
                used_set.clone(),
                true,
                BTreeSet::from(["main".to_owned()]),
                false,
                BTreeSet::new(),
            )
            .is_err());
            return Ok(());
        }
        let used = UsedCaps::new(
            used_set.clone(),
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let declared = if declare_all {
            used_set
        } else {
            BTreeSet::new()
        };

        let verdict = verify_factory_discreetness(&used, &declared);
        if !certified {
            prop_assert_eq!(verdict, Err(DiscreetnessRefusal::UncertifiedScan));
        } else if include_http && !declare_all {
            prop_assert!(matches!(verdict, Err(DiscreetnessRefusal::UndeclaredUse { .. })), "expected Err");
        } else if include_http {
            prop_assert!(verdict.is_err());
            let proj = sense_key_projection(&used.partition_by_purity());
            prop_assert!(proj.is_err());
        } else {
            prop_assert!(verdict.is_ok());
            let proj = sense_key_projection(&used.partition_by_purity()).unwrap();
            prop_assert!(proj.read_only.is_empty());
        }
    }

    #[test]
    fn surface_host_edit_with_retry_appends_cleanly_and_serializes(
        text in "[a-zA-Z0-9 ]{1,40}",
        t0 in 10u64..5_000,
    ) {
        let mut surfaces = WorkSurfaces::new("world-host");
        let owner = SurfaceActor::owner("alice");
        let registry = RoleRegistry::new("world-alpha");
        let mut roles = BTreeMap::new();
        roles.insert(
            "owner".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        );
        surfaces
            .define_document(
                &owner,
                DocumentDefinition {
                    name: "spec".to_owned(),
                    conflict_model: ConflictModel::LastWriterWins,
                    roles,
                },
                t0,
            )
            .unwrap();

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());

        let outcome = host
            .edit_with_retry(&registry, &owner, "spec", 3, t0 + 1, |_, _| {
                Some(EditOp::Append { text: text.clone() })
            })
            .unwrap();
        prop_assert!(matches!(outcome, RetryOutcome::Edited { rejections: 0, .. }), "expected Edited");

        let mut final_surfaces = host.into_surfaces();
        let doc = final_surfaces
            .document(&registry, &owner, "spec", t0 + 2)
            .unwrap();
        prop_assert_eq!(doc.content, text);
    }
}
