//! Cross-module property-based tests for `embed_coupling` and `creation_cap`
//! (`2026-12-26T19:50:10Z`, Refs #4403, Refs #25105).

use id_caps::composition_purity::CapabilityProfile;
use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, Namespace, ObjectKind,
    SourceEvent,
};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn valid_ns(s: &str) -> Result<Namespace, id_caps::creation_cap::NameError> {
    Namespace::new(s)
}

fn valid_kind(s: &str) -> Result<ObjectKind, id_caps::creation_cap::NameError> {
    ObjectKind::new(s)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_embed_coupling_disclosure_and_admission_invariants(
        host_idx in prop::collection::vec(0usize..8, 0..4),
        child_idx in prop::collection::vec(0usize..8, 0..4),
        dir_code in 0u8..3,
        include_channel in any::<bool>(),
        include_unannotated in any::<bool>(),
    ) {
        let all_names = PROVIDER_REGISTRY.ordered_names();
        let cap_len = all_names.len();
        prop_assume!(cap_len > 0);

        let mut host_names = BTreeSet::new();
        for i in host_idx {
            host_names.insert(all_names[i % cap_len].to_owned());
        }
        let mut child_names = BTreeSet::new();
        for i in child_idx {
            child_names.insert(all_names[i % cap_len].to_owned());
        }
        if include_unannotated {
            child_names.insert("custom.unannotated.cap".to_owned());
        }

        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let direction = match dir_code {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        prop_assert_eq!(
            direction.carries_host_data(),
            matches!(direction, CouplingDirection::HostToChild | CouplingDirection::Both)
        );

        let channels = if include_channel {
            vec![EmbedChannel::new("props.data", direction)]
        } else {
            Vec::new()
        };

        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);
        prop_assert_eq!(eval.admitted(), eval.refusals.is_empty());
        prop_assert!(eval.envelope_level >= eval.host_reducer_level);
        prop_assert!(eval.envelope_level >= eval.child_level);

        match eval.kind {
            EmbedKind::ViewportOnly => {
                prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate");
            }
            EmbedKind::DataCoupled => {
                prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected Union");
            }
        }

        if include_unannotated {
            prop_assert!(eval.unannotated.contains("custom.unannotated.cap"));
            prop_assert!(!eval.admitted());
            prop_assert!(eval.refusals.iter().any(|r| matches!(r, EmbedRefusal::UnannotatedProviders { .. })), "expected UnannotatedProviders");

            let waived = eval.unannotated.clone();
            let eval_waived = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);
            prop_assert!(!eval_waived.refusals.iter().any(|r| matches!(r, EmbedRefusal::UnannotatedProviders { .. })), "expected UnannotatedProviders");
            if host.certified && child.certified {
                prop_assert!(eval_waived.admitted());
            }
        }
    }

    #[test]
    fn prop_creation_rights_lattice_and_name_bounds(
        a in 0u8..8,
        b in 0u8..8,
        ns_len in 1usize..=20,
        kind_len in 1usize..=20,
    ) {
        let ra = CreationRights::from_bits(a);
        let rb = CreationRights::from_bits(b);
        prop_assert_eq!(ra.is_some(), a <= 0b11);
        prop_assert_eq!(rb.is_some(), b <= 0b11);

        if let (Some(x), Some(y)) = (ra, rb) {
            prop_assert_eq!(x.bits(), a);
            prop_assert_eq!(x.union(y), y.union(x));
            prop_assert_eq!(x.union(x), x);
            prop_assert!(x.union(y).contains(x));
            prop_assert!(x.union(y).contains(y));
            prop_assert!(CreationRights::ALL.contains(x));
            prop_assert!(x.contains(CreationRights::NONE));
        }

        let ns_str = "a".repeat(ns_len);
        let kind_str = "k".repeat(kind_len);
        prop_assert!(valid_ns(&ns_str).is_ok());
        prop_assert!(valid_kind(&kind_str).is_ok());

        prop_assert!(valid_ns("").is_err());
        prop_assert!(valid_kind("").is_err());
        prop_assert!(valid_ns(&"a".repeat(MAX_NAMESPACE_LEN + 1)).is_err());
        prop_assert!(valid_kind(&"k".repeat(MAX_KIND_LEN + 1)).is_err());
    }

    #[test]
    fn prop_creation_cap_attenuation_monotonicity(
        quota in 2u64..100,
        expires_at in 50u64..500,
        narrow_quota in 1u64..100,
        narrow_exp in 1u64..500,
        nonce in any::<u64>(),
    ) {
        let ns = valid_ns("world.notes");
        let k1 = valid_kind("note");
        let k2 = valid_kind("tag");
        prop_assert!(ns.is_ok() && k1.is_ok() && k2.is_ok());
        if let (Ok(namespace), Ok(kind1), Ok(kind2)) = (ns, k1, k2) {
            let cap_res = CreationCap::issue(CreationGrant {
                holder: "agent-a".to_owned(),
                namespace,
                kinds: BTreeSet::from([kind1.clone(), kind2]),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce,
            });
            prop_assert!(cap_res.is_ok());
            if let Ok(cap) = cap_res {
                let target_quota = narrow_quota.min(quota);
                let target_exp = narrow_exp.min(expires_at);
                let narrowed = cap.attenuate(&Attenuation {
                    kinds: Some(BTreeSet::from([kind1])),
                    rights: Some(CreationRights::OBJECTS),
                    quota: Some(target_quota),
                    expires_at: Some(target_exp),
                });
                prop_assert!(narrowed.is_ok());
                if let Ok(child) = narrowed {
                    prop_assert!(child.kinds.is_subset(&cap.kinds));
                    prop_assert!(cap.rights.contains(child.rights));
                    prop_assert!(child.quota <= cap.quota);
                    prop_assert!(child.expires_at <= cap.expires_at);
                }

                let widen_quota = cap.attenuate(&Attenuation {
                    kinds: None,
                    rights: None,
                    quota: Some(quota.saturating_add(1)),
                    expires_at: None,
                });
                prop_assert!(widen_quota.is_err());

                let widen_exp = cap.attenuate(&Attenuation {
                    kinds: None,
                    rights: None,
                    quota: None,
                    expires_at: Some(expires_at.saturating_add(1)),
                });
                prop_assert!(widen_exp.is_err());
            }
        }
    }

    #[test]
    fn prop_creation_ledger_quota_and_provenance_sequence(
        quota in 1u64..=10,
        expires_at in 100u64..500,
        nonce in any::<u64>(),
    ) {
        let ns = valid_ns("world.items");
        let kind = valid_kind("card");
        prop_assert!(ns.is_ok() && kind.is_ok());
        if let (Ok(namespace), Ok(obj_kind)) = (ns, kind) {
            let cap_res = CreationCap::issue(CreationGrant {
                holder: "agent-q".to_owned(),
                namespace: namespace.clone(),
                kinds: BTreeSet::from([obj_kind.clone()]),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce,
            });
            prop_assert!(cap_res.is_ok());
            if let Ok(cap) = cap_res {
                let mut ledger = CreationLedger::new();
                let req = CreationRequest {
                    namespace,
                    kind: obj_kind,
                    act: CreationAct::Object,
                    source: SourceEvent::Bridge {
                        network: "irc".to_owned(),
                        message_id: "m1".to_owned(),
                    },
                };

                let mut digests = BTreeSet::new();
                for step in 1..=quota {
                    let auth = ledger.authorize(&cap, &req, expires_at - 1);
                    prop_assert!(auth.is_ok());
                    if let Ok(prov) = auth {
                        prop_assert_eq!(prov.sequence, step);
                        prop_assert!(digests.insert(prov.digest()));
                    }
                }
                prop_assert_eq!(ledger.used(&cap.grant), quota);

                for _ in 0..3 {
                    let denied = ledger.authorize(&cap, &req, expires_at - 1);
                    prop_assert!(matches!(denied, Err(CreationDenial::QuotaExhausted(_))));
                }
                prop_assert_eq!(ledger.used(&cap.grant), quota);
                prop_assert_eq!(ledger.exhaustion_events().len(), 1);

                let expired = ledger.authorize(&cap, &req, expires_at);
                prop_assert!(matches!(expired, Err(CreationDenial::Expired { .. })), "expected Expired");
            }
        }
    }
}
