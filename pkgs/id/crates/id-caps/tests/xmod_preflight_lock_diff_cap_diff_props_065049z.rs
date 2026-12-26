#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `preflight`, `lock_diff`, and
//! `cap_diff` (Refs #20785, Refs #4403).

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE, CLASS_WORLD_RECORDS,
    CLASS_WORLD_STORAGE,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const SAMPLE_CLASSES: [&str; 17] = [
    CLASS_NONE,
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_WORLD_RECORDS,
    CLASS_WORLD_STORAGE,
    CLASS_DEVICE_SCREEN,
    CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

fn sample_class_strategy() -> impl Strategy<Value = &'static str> {
    prop::sample::select(SAMPLE_CLASSES.to_vec())
}

fn class_set_strategy() -> impl Strategy<Value = BTreeSet<&'static str>> {
    prop::collection::btree_set(sample_class_strategy(), 0..=8)
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn simple_lock_expr_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        prop::sample::select(vec!["guest", "participant", "reviewer", "builder"])
            .prop_map(|r| LockExpr::Role(r.to_owned())),
        prop::sample::select(vec!["trusted", "muted", "verified", "beta"])
            .prop_map(|t| LockExpr::Tag(t.to_owned())),
        (
            prop::sample::select(vec!["guest", "participant", "reviewer"]),
            prop::sample::select(vec!["trusted", "verified"]),
        )
            .prop_map(|(r, t)| LockExpr::AllOf(vec![
                LockExpr::Role(r.to_owned()),
                LockExpr::Tag(t.to_owned()),
            ])),
        (
            prop::sample::select(vec!["guest", "participant", "reviewer"]),
            prop::sample::select(vec!["trusted", "verified"]),
        )
            .prop_map(|(r, t)| LockExpr::AnyOf(vec![
                LockExpr::Role(r.to_owned()),
                LockExpr::Tag(t.to_owned()),
            ])),
    ]
}

fn domain_locks_strategy() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(verb_strategy(), simple_lock_expr_strategy(), 0..=5)
}

fn admission_facts_strategy() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(
            prop::sample::select(vec!["guest", "participant", "reviewer", "builder"])
                .prop_map(str::to_owned),
            0..=3,
        ),
        prop::collection::btree_set(
            prop::sample::select(vec!["trusted", "muted", "verified", "beta"])
                .prop_map(str::to_owned),
            0..=3,
        ),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            roles,
            tags,
            ..AdmissionFacts::default()
        })
}

fn cap_name_pool_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(vec![
            "fs.scoped",
            "http.fetch",
            "chat.say",
            "chat.read",
            "kv.get",
            "kv.set",
            "clock.now",
            "unknown.custom.cap",
        ])
        .prop_map(str::to_owned),
        0..=6,
    )
}

fn component_pool_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(vec!["audio", "canvas", "storage", "net", "gamepad"])
            .prop_map(str::to_owned),
        0..=4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. Subsumption is reflexive, cap.none is bottom, unknown is isolated, and net.host.* validates hosts.
    #[test]
    fn cap_diff_subsumption_preorder_and_unknown_isolation(
        c in sample_class_strategy(),
        host in "[a-z0-9.-]{1,20}",
    ) {
        prop_assert!(subsumes(c, c));
        prop_assert!(subsumes(c, CLASS_NONE));

        if c != CLASS_UNKNOWN && c != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, c));
            prop_assert!(!subsumes(c, CLASS_UNKNOWN));
        }

        // Layout ladder transitivity and asymmetry.
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_BACKGROUND));

        // Per-host network class subsumed by net.out iff non-empty, no '*', no whitespace/control.
        let per_host = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &per_host));
        prop_assert!(!subsumes(&per_host, CLASS_NET_OUT));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.*.example.com"));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));
    }

    /// 2. maximal_classes is idempotent, covers the input set, and yields a strict antichain.
    #[test]
    fn cap_diff_maximal_classes_idempotent_and_antichain(classes in class_set_strategy()) {
        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);

        for &c in &classes {
            prop_assert!(covered_by(&max1, c));
        }
        for &a in &max1 {
            for &b in &max1 {
                if a != b {
                    prop_assert!(!subsumes(a, b));
                }
            }
        }
    }

    /// 3. cap_diff::compare is monotonic, self-silent, sorted, and uncomputable_diff fails closed.
    #[test]
    fn cap_diff_compare_monotonicity_silence_and_uncomputable(
        baseline in class_set_strategy(),
        new_set in class_set_strategy(),
        extra_base in sample_class_strategy(),
    ) {
        let self_diff = compare(&baseline, &baseline);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        let diff = compare(&baseline, &new_set);
        prop_assert_eq!(diff.is_silent(), !diff.triggers());
        prop_assert_eq!(diff.len(), diff.new_classes.len());

        // Sorted and deduplicated.
        for pair in diff.new_classes.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Expanding the baseline never introduces new uncovered classes.
        let mut wider_base = baseline.clone();
        wider_base.insert(extra_base);
        let wider_diff = compare(&wider_base, &new_set);
        for cls in &wider_diff.new_classes {
            prop_assert!(diff.contains(cls));
        }

        // Uncomputable diff always fails closed with CLASS_UNKNOWN.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
        prop_assert_eq!(uncomp.len(), 1);
    }

    /// 4. message_set drops cap.none, excludes optional names, and maps unregistered names to unknown.
    #[test]
    fn cap_diff_message_set_optional_exclusion_and_fail_closed_unknown(
        declared in cap_name_pool_strategy(),
        optional in cap_name_pool_strategy(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        prop_assert!(!msgs.contains(CLASS_NONE));
        prop_assert_eq!(&msgs, &maximal_classes(&msgs));

        // Adding a guaranteed-unregistered name (not in optional) forces CLASS_UNKNOWN.
        let unknown_name = format!("unregistered.cap.{unknown_suffix}");
        let mut with_unknown = declared.clone();
        with_unknown.insert(unknown_name.clone());
        let msgs_unknown = message_set(&PROVIDER_REGISTRY, &with_unknown, &optional);
        prop_assert!(msgs_unknown.contains(CLASS_UNKNOWN));

        // Marking that unregistered name optional excludes it from the message set.
        let mut opt_with_unknown = optional;
        opt_with_unknown.insert(unknown_name);
        let msgs_opt = message_set(&PROVIDER_REGISTRY, &with_unknown, &opt_with_unknown);
        prop_assert_eq!(msgs_opt, msgs);
    }

    /// 5. diff_locks is reflexive, verb-ordered, and symmetric across Added/Removed/Changed.
    #[test]
    fn lock_diff_reflexive_symmetry_and_verb_ordering(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strictly ordered by Verb.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        // Exact Added <-> Removed and Changed before/after symmetry.
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fn1, depth: fd1, .. },
                    LockChange::Removed { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                    prop_assert!(f.is_added());
                    prop_assert!(r.is_removed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fn1));
                }
                (
                    LockChange::Removed { nodes: fn1, depth: fd1, .. },
                    LockChange::Added { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                    prop_assert!(f.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                }
                _ => prop_assert!(false, "mismatched symmetric LockChange variants: {:?} vs {:?}", f, r),
            }
        }
    }

    /// 6. assess_effect is reflexive, neutral on empty probes, and swaps Widens <-> Narrows on reversal.
    #[test]
    fn lock_diff_assess_effect_symmetry_and_empty_probes_neutral(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
        verb in verb_strategy(),
        probes in prop::collection::vec(admission_facts_strategy(), 0..=8),
    ) {
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&before, &after, verb, &[]), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);

        // Helper predicates match enum variant.
        prop_assert_eq!(fwd.is_widening(), matches!(fwd, LockEffect::Widens | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_narrowing(), matches!(fwd, LockEffect::Narrows | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_neutral(), matches!(fwd, LockEffect::Neutral));
        prop_assert!(!fwd.as_str().is_empty());
    }

    /// 7. Adding a lock from unlocked defaults narrows; removing widens; reordering AnyOf/AllOf is neutral.
    #[test]
    fn lock_diff_add_remove_and_reorder_semantics(
        verb in verb_strategy(),
        probes in prop::collection::vec(admission_facts_strategy(), 1..=8),
    ) {
        let empty = DomainLocks::new();
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));

        let mut locked = DomainLocks::new();
        locked.insert(verb, LockExpr::Role("reviewer".to_owned()));

        // Adding a lock to an unlocked verb can never widen.
        let add_eff = assess_effect(&empty, &locked, verb, &probes);
        prop_assert!(!add_eff.is_widening());
        let any_lacks_reviewer = probes.iter().any(|p| !p.roles.contains("reviewer"));
        if any_lacks_reviewer {
            prop_assert_eq!(add_eff, LockEffect::Narrows);
        } else {
            prop_assert_eq!(add_eff, LockEffect::Neutral);
        }

        // Removing the lock can never narrow.
        let rem_eff = assess_effect(&locked, &empty, verb, &probes);
        prop_assert!(!rem_eff.is_narrowing());

        // Reordering AnyOf children is semantically neutral.
        let mut ord_a = DomainLocks::new();
        ord_a.insert(
            verb,
            LockExpr::AnyOf(vec![
                LockExpr::Role("guest".to_owned()),
                LockExpr::Tag("trusted".to_owned()),
            ]),
        );
        let mut ord_b = DomainLocks::new();
        ord_b.insert(
            verb,
            LockExpr::AnyOf(vec![
                LockExpr::Tag("trusted".to_owned()),
                LockExpr::Role("guest".to_owned()),
            ]),
        );
        prop_assert_eq!(assess_effect(&ord_a, &ord_b, verb, &probes), LockEffect::Neutral);
    }

    /// 8. preflight fails closed on uncertified scans, sorts disagreements, and blocks iff blocking().count() > 0.
    #[test]
    fn preflight_fail_closed_uncertified_and_disagreement_blocking_rules(
        decl_caps in cap_name_pool_strategy(),
        scan_caps in cap_name_pool_strategy(),
        off_caps in cap_name_pool_strategy(),
        decl_comps in component_pool_strategy(),
        off_comps in component_pool_strategy(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: decl_comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: off_caps.clone(),
            components: off_comps.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);

        // Disagreements are strictly sorted and deduplicated.
        for pair in report.disagreements.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // passes() iff zero blocking disagreements.
        prop_assert_eq!(report.passes(), report.blocking().count() == 0);

        // Uncertified scan always blocks with ScanUncertified.
        let has_uncertified = report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::ScanUncertified);
        prop_assert_eq!(has_uncertified, !certified);
        if !certified {
            prop_assert!(!report.passes());
        }

        // Over-declaration alone (declared subset of offered, scanned subset of declared, components offered, certified) passes.
        let expected_pass = certified
            && scan_caps.is_subset(&decl_caps)
            && decl_caps.is_subset(&off_caps)
            && decl_comps.is_subset(&off_comps);
        prop_assert_eq!(report.passes(), expected_pass);
    }

    /// 9. CompoundDisclosure::ScopedFsPlusHttp fires iff both fs.scoped and http.fetch are offered and prospective.
    #[test]
    fn preflight_compound_disclosure_triggers_only_when_offered(
        decl_caps in cap_name_pool_strategy(),
        scan_caps in cap_name_pool_strategy(),
        off_caps in cap_name_pool_strategy(),
    ) {
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified: true,
        };
        let offered = OfferedSide {
            capabilities: off_caps.clone(),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let prospective_has = |cap: &str| {
            off_caps.contains(cap) && (decl_caps.contains(cap) || scan_caps.contains(cap))
        };
        let expected_disclosure = prospective_has("fs.scoped") && prospective_has("http.fetch");

        if expected_disclosure {
            prop_assert_eq!(report.disclosures.len(), 1);
            prop_assert_eq!(&report.disclosures[0], &CompoundDisclosure::ScopedFsPlusHttp);
            prop_assert_eq!(
                report.disclosures[0].code(),
                "compound.exfiltration.scoped_fs_plus_http"
            );
            prop_assert!(!report.disclosures[0].message().is_empty());
        } else {
            prop_assert!(report.disclosures.is_empty());
        }
    }

    /// 10. End-to-end consistency between passing preflight and fail-closed cap_diff baseline comparison.
    #[test]
    fn preflight_and_cap_diff_end_to_end_consistency(
        caps in cap_name_pool_strategy(),
        unknown_suffix in "[a-z0-9]{1,10}",
    ) {
        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: caps.clone(),
            certified: true,
        };
        let offered = OfferedSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(report.passes());

        let empty_opt = BTreeSet::new();
        let baseline = message_set(&PROVIDER_REGISTRY, &caps, &empty_opt);
        prop_assert!(compare(&baseline, &baseline).is_silent());

        // Adding a new unregistered capability still passes three-way preflight if all three agree,
        // yet cap_diff against the previous baseline must fail closed with CLASS_UNKNOWN unless
        // the baseline already carried CLASS_UNKNOWN.
        let mut next_caps = caps;
        next_caps.insert(format!("novel.unregistered.{unknown_suffix}"));
        let next_msgs = message_set(&PROVIDER_REGISTRY, &next_caps, &empty_opt);
        prop_assert!(next_msgs.contains(CLASS_UNKNOWN));

        let diff = compare(&baseline, &next_msgs);
        if baseline.contains(CLASS_UNKNOWN) {
            prop_assert!(!diff.has_unknown());
        } else {
            prop_assert!(diff.triggers());
            prop_assert!(diff.has_unknown());
        }
    }
}
