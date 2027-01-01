//! Property-based tests for `id_caps::lock_diff` and `id_caps::platform_operand` (Run 154636z).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{Absence, Fallback, OptionalSpecialization, evaluate_on_platform};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        Just(LockExpr::Role("member".to_owned())),
        Just(LockExpr::Role("moderator".to_owned())),
        Just(LockExpr::Role("builder".to_owned())),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Role("builder".to_owned()),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Role("moderator".to_owned()),
        ])),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=4)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    prop::collection::btree_set(
        prop_oneof![
            Just("member".to_owned()),
            Just("moderator".to_owned()),
            Just("builder".to_owned()),
        ],
        0..=3,
    )
    .prop_map(|roles| AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    })
}

fn make_profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: pure.iter().map(|s| (*s).to_owned()).collect(),
        impure: impure.iter().map(|s| (*s).to_owned()).collect(),
        certified: true,
    }
}

fn make_platform(
    platform_name: &str,
    components: &[&str],
    offered: &[&str],
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform_name.to_owned(),
        identity: ProviderIdentity([7_u8; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

proptest! {
    #[test]
    fn diff_locks_is_antisymmetric_sorted_and_empty_on_self(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        let mut prev_verb: Option<Verb> = None;
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            if let Some(prev) = prev_verb {
                prop_assert!(prev < f.verb());
            }
            prev_verb = Some(f.verb());

            let kind_flags = usize::from(f.is_added()) + usize::from(f.is_removed()) + usize::from(f.is_changed());
            prop_assert_eq!(kind_flags, 1);

            match (f, r) {
                (
                    LockChange::Added { nodes, depth, .. },
                    LockChange::Removed { nodes: rn, depth: rd, .. },
                ) => {
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(nodes, rn);
                    prop_assert_eq!(depth, rd);
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*nodes));
                    prop_assert_eq!(f.before_depth(), None);
                    prop_assert_eq!(f.after_depth(), Some(*depth));
                }
                (
                    LockChange::Removed { nodes, depth, .. },
                    LockChange::Added { nodes: rn, depth: rd, .. },
                ) => {
                    prop_assert_eq!(f.kind_name(), "removed");
                    prop_assert_eq!(r.kind_name(), "added");
                    prop_assert_eq!(nodes, rn);
                    prop_assert_eq!(depth, rd);
                    prop_assert_eq!(f.before_nodes(), Some(*nodes));
                    prop_assert_eq!(f.after_nodes(), None);
                }
                (
                    LockChange::Changed { before_nodes, after_nodes, before_depth, after_depth, .. },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert_eq!(before_nodes, ran);
                    prop_assert_eq!(after_nodes, rbn);
                    prop_assert_eq!(before_depth, rad);
                    prop_assert_eq!(after_depth, rbd);
                }
                _ => prop_assert!(false, "diff_locks reverse variant mismatch"),
            }
        }
    }

    #[test]
    fn assess_effect_symmetry_and_lock_or_pass_defaults(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..=8),
    ) {
        prop_assert_eq!(assess_effect(&before, &after, verb, &[]), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
        prop_assert_eq!(fwd.is_widening(), matches!(fwd, LockEffect::Widens | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_narrowing(), matches!(fwd, LockEffect::Narrows | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_neutral(), matches!(fwd, LockEffect::Neutral));
        prop_assert!(!fwd.as_str().is_empty());

        let expr = lock_or_pass(&before, verb);
        if let Some(configured) = before.get(&verb) {
            prop_assert_eq!(&expr, configured);
        } else {
            prop_assert_eq!(expr, LockExpr::Const(true));
        }
    }

    #[test]
    fn evaluate_on_platform_embed_preserves_parent_and_degrades_cleanly(
        has_accel_comp in any::<bool>(),
        has_gpu_cap in any::<bool>(),
        has_canvas_comp in any::<bool>(),
        has_canvas_cap in any::<bool>(),
    ) {
        let mut comps = Vec::new();
        let mut caps = Vec::new();
        if has_accel_comp {
            comps.push("accelerator");
        }
        if has_gpu_cap {
            caps.push("gpu.compute");
        }
        if has_canvas_comp {
            comps.push("canvas");
        }
        if has_canvas_cap {
            caps.push("canvas.draw");
        }

        let parent = make_profile(&["layout.self"], &[]);
        let child = make_profile(&["Screen"], &[]);
        let decl = make_platform("desk", &comps, &caps);
        let specs = vec![
            OptionalSpecialization {
                component: "accelerator".to_owned(),
                profile: make_profile(&[], &["gpu.compute"]),
                fallback: Fallback::Unspecialized,
            },
            OptionalSpecialization {
                component: "canvas".to_owned(),
                profile: make_profile(&["canvas.draw"], &[]),
                fallback: Fallback::Unspecialized,
            },
        ];

        let composed = match evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected refusal: {err}"))),
        };

        prop_assert_eq!(composed.integrated.len() + composed.degraded.len(), specs.len());
        prop_assert_eq!(composed.integrated.contains(&"accelerator".to_owned()), has_accel_comp && has_gpu_cap);
        prop_assert_eq!(composed.integrated.contains(&"canvas".to_owned()), has_canvas_comp && has_canvas_cap);
        prop_assert!(composed.outcome.unified.is_none());

        for deg in &composed.degraded {
            if deg.component == "accelerator" {
                if !has_accel_comp {
                    prop_assert_eq!(&deg.why, &Absence::MissingComponent);
                } else {
                    prop_assert_eq!(&deg.why, &Absence::MissingCapabilities(vec!["gpu.compute".to_owned()]));
                }
            }
        }
    }

    #[test]
    fn evaluate_on_platform_refuse_names_all_missing_required_specs(
        miss_a in any::<bool>(),
        miss_b in any::<bool>(),
    ) {
        prop_assume!(miss_a || miss_b);
        let mut comps = Vec::new();
        let mut caps = Vec::new();
        if !miss_a {
            comps.push("accel_a");
            caps.push("cap.a");
        }
        if !miss_b {
            comps.push("accel_b");
            caps.push("cap.b");
        }
        let parent = make_profile(&["layout.self"], &[]);
        let child = make_profile(&["Screen"], &[]);
        let decl = make_platform("kiosk", &comps, &caps);
        let specs = vec![
            OptionalSpecialization {
                component: "accel_a".to_owned(),
                profile: make_profile(&["cap.a"], &[]),
                fallback: Fallback::Refuse,
            },
            OptionalSpecialization {
                component: "accel_b".to_owned(),
                profile: make_profile(&["cap.b"], &[]),
                fallback: Fallback::Refuse,
            },
        ];

        let err = match evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) {
            Err(e) => e,
            Ok(_) => return Err(TestCaseError::fail("expected RequiredAbsent error")),
        };

        prop_assert_eq!(err.platform.as_str(), "kiosk");
        let names: BTreeSet<&str> = err.missing.iter().map(|d| d.component.as_str()).collect();
        prop_assert_eq!(names.contains("accel_a"), miss_a);
        prop_assert_eq!(names.contains("accel_b"), miss_b);
        let rendered = err.to_string();
        prop_assert!(rendered.contains("kiosk"));
        for d in &err.missing {
            prop_assert!(rendered.contains(d.component.as_str()));
        }
    }
}
