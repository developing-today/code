//! The capability-change comparison — #5999 §6's contract, consumed by
//! the change notice of #5959 (implementation issue #12921).
//!
//! The comparison is over user-meaningful capability **classes** (the
//! vocabulary in [`crate::cap_class`]), never raw capability names:
//!
//! ```text
//! classes(S)   = { class(n) : n ∈ S }              // unknown names → `unknown`
//! messages(S)  = maximal( classes(S) \ {cap.none} ) // maximal under ≼
//! N            = messages(requested ∪ platform_bound)
//! trigger      = ∃ c ∈ N : ¬(∃ b ∈ B : c ≼ b)
//! new_classes  = { c ∈ N : ¬(∃ b ∈ B : c ≼ b) }    // exactly what the notice names
//! ```
//!
//! `B` is the accepted baseline — the message set the user last
//! explicitly approved for a world, stored by
//! [`crate::cap_baseline`]. The trigger is a pure function of
//! `(B, N, ≼, table_version)`: no clocks, no history, no heuristics
//! (#5999 §6 givens). Fail-closed throughout (#5999 §7 invariant 4 and
//! 10): an unknown name or class id resolves to the `unknown` class,
//! which nothing covers, and a comparison that cannot be computed at
//! all is a trigger carrying `unknown` ([`uncomputable_diff`]) — the
//! connect stage that decides uncomputability lives in #12921's
//! follow-on slice; this module is the pure core it calls.
//!
//! Optional capabilities are not authority the world holds on connect
//! (#5999 §4 rule 6): names the registry entry marks optional are
//! excluded before classes are computed. Used-set changes never enter
//! the comparison at all (#5999 §5): the declared set is compared, the
//! used set is only shown.

use std::collections::BTreeSet;

use crate::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE,
};
use crate::world_caps::{ProviderRegistry, is_sensor_cap};

/// The subsumption order of #5999 §3.1: `subsumes(covering, covered)`
/// is `covered ≼ covering` — accepting `covering` means accepting
/// `covered`.
///
/// The declared facts, and nothing else:
///
/// - `c ≼ c` for every class (reflexivity);
/// - `cap.none ≼ c` for every class `c` — a messageless capability is
///   implied by anything (in practice `cap.none` is dropped from
///   message sets before the comparison; the relation is stated for
///   completeness of the lattice);
/// - `fs.sandbox ≼ fs.read.arbitrary`;
/// - `device.microphone ≼ device.microphone.capture` (#13004 §5 —
///   accepting raw audio out covers on-device transcription, never the
///   reverse);
/// - `cap.none ≼ layout.page ≼ layout.pages ≼ layout.background`
///   (4-tier layout introspection ladder, including transitive
///   `layout.page ≼ layout.background`);
/// - `net.host.<name> ≼ net.out` for every per-host class.
///
/// In particular `unknown` is subsumed by nothing but itself and
/// subsumes nothing but itself (#5999 §2.4), and collapse is never
/// inferred from a shared prefix, a shared `RequiredScope`, or a
/// shared `ProviderKind` (#5999 §3.1, §7 invariant 7): `chat.read`
/// and `chat.write` are incomparable, as are `device.keyboard` and
/// `device.screen`.
#[must_use]
pub fn subsumes(covering: &str, covered: &str) -> bool {
    if covered == covering {
        return true;
    }
    if covered == CLASS_NONE {
        return true;
    }
    match (covered, covering) {
        (CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY)
        | (CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE)
        | (CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES | CLASS_LAYOUT_BACKGROUND)
        | (CLASS_LAYOUT_PAGES, CLASS_LAYOUT_BACKGROUND) => true,
        (narrow, CLASS_NET_OUT) => narrow.strip_prefix("net.host.").is_some_and(|host| {
            !host.is_empty()
                && !host.contains('*')
                && !host.chars().any(|c| c.is_control() || c.is_whitespace())
        }),
        _ => false,
    }
}

/// Whether any class in `baseline` covers `class` under [`subsumes`]
/// — the `∃ b ∈ B : class ≼ b` of #5999 §6.
#[must_use]
pub fn covered_by(baseline: &BTreeSet<&str>, class: &str) -> bool {
    baseline.iter().any(|b| subsumes(b, class))
}

/// The maximal classes of a class set under the subsumption order.
///
/// A class drops out when a broader class in the same set subsumes
/// it (#5999 §3.2 rule 5). This maximalisation is what implements
/// the collapse rule — within one class, membership is invisible,
/// and a broader accepted class covers a narrower new one.
#[must_use]
pub fn maximal_classes<'a>(classes: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
    classes
        .iter()
        .copied()
        .filter(|c| !classes.iter().any(|d| d != c && subsumes(d, c)))
        .collect()
}

/// The message set of a declared capability-name set (#5999 §6).
///
/// Each name is mapped to its class through the registry
/// (fail-closed — an unregistered name, or a name whose class
/// assignment is undesigned, resolves to `unknown`), `cap.none` is
/// dropped, and the result is maximalised under the subsumption
/// order.
///
/// `declared` is the set the comparison reads — `requested ∪
/// platform_bound` at the connect stage. A `*` in it is a defect of
/// the registry entry, not a shortcut (#5999 §3.3): it is expanded
/// over the catalog exactly as the ledger expands a `*` grant —
/// every registered name except sensor caps, which always need an
/// explicit entry — and nothing about `*` turns off the trigger.
/// Names in `optional` are excluded before classes are computed
/// (#5999 §4 rule 6).
#[must_use]
pub fn message_set(
    registry: &ProviderRegistry,
    declared: &BTreeSet<String>,
    optional: &BTreeSet<String>,
) -> BTreeSet<&'static str> {
    let mut classes: BTreeSet<&str> = BTreeSet::new();
    if declared.contains("*") {
        for entry in registry.entries() {
            if !is_sensor_cap(entry.name) && !optional.contains(entry.name) {
                classes.insert(registry.class_for_name(entry.name).id);
            }
        }
    }
    for name in declared {
        if name != "*" && !optional.contains(name.as_str()) {
            classes.insert(registry.class_for_name(name).id);
        }
    }
    classes.remove(CLASS_NONE);
    maximal_classes(&classes)
}

/// The outcome of comparing a new message set `N` against the
/// accepted baseline `B` (#5999 §6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapDiff {
    /// The classes in `N` not covered by `B` — exactly what the
    /// notice names, one plain-language line each (#5959 §3.1).
    /// Sorted, so the surface renders them in a stable order.
    pub new_classes: Vec<String>,
}

impl CapDiff {
    /// Whether the comparison triggers the change notice: a class in
    /// `N` is not covered by `B` (#5999 §4 rule 1 — the whole
    /// trigger; removals, within-class moves, messageless and
    /// optional additions, and used-set-only changes are silent).
    #[must_use]
    pub const fn triggers(&self) -> bool {
        !self.new_classes.is_empty()
    }

    /// Whether the comparison is silent (no uncovered classes).
    #[must_use]
    pub const fn is_silent(&self) -> bool {
        self.new_classes.is_empty()
    }

    /// Number of uncovered capability classes in this diff.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.new_classes.len()
    }

    /// Whether `class` appears among the uncovered classes.
    #[must_use]
    pub fn contains(&self, class: &str) -> bool {
        self.new_classes.iter().any(|entry| entry == class)
    }

    /// Whether the diff contains the fail-closed `unknown` class.
    #[must_use]
    pub fn has_unknown(&self) -> bool {
        self.contains(crate::cap_class::CLASS_UNKNOWN)
    }
}

/// Compare `new` (a message set computed by [`message_set`]) against
/// `baseline` (the accepted message set). Pure: the verdict depends
/// only on the two sets and the subsumption order (#5999 §7
/// invariant 1).
#[must_use]
pub fn compare(baseline: &BTreeSet<&str>, new: &BTreeSet<&str>) -> CapDiff {
    CapDiff {
        new_classes: new
            .iter()
            .copied()
            .filter(|c| !covered_by(baseline, c))
            .map(ToOwned::to_owned)
            .collect(),
    }
}

/// The fail-closed diff for a comparison that cannot be computed.
///
/// Missing manifest data, an unparseable class, version skew
/// (#5999 §7 invariant 10, #5959 §3.2): a trigger carrying the single
/// `unknown` class. Silence requires understanding; an unparseable
/// world is a prompting world.
#[must_use]
pub fn uncomputable_diff() -> CapDiff {
    CapDiff {
        new_classes: vec![crate::cap_class::CLASS_UNKNOWN.to_owned()],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::cap_class::{
        CLASS_APP_IPC, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_CLIPBOARD_READ,
        CLASS_DEVICE_CLIPBOARD_WRITE, CLASS_DEVICE_FORM, CLASS_DEVICE_KEYBOARD,
        CLASS_DEVICE_LOCATION, CLASS_DEVICE_NOTIFY, CLASS_DEVICE_SCREEN, CLASS_DEVICE_SPEAKER,
        CLASS_EXEC_PYTHON, CLASS_FS_READ_SELECTED, CLASS_LAYOUT_INTEGRATE, CLASS_STREAM_WRITE,
        CLASS_UNKNOWN, CLASS_WORLD_NOTIFY, CLASS_WORLD_PORTAL, CLASS_WORLD_PRESENCE,
        CLASS_WORLD_RECORDS, CLASS_WORLD_SCHEDULE, CLASS_WORLD_STORAGE,
    };
    use crate::world_caps::PROVIDER_REGISTRY;

    fn names(set: &[&str]) -> BTreeSet<String> {
        set.iter().copied().map(ToOwned::to_owned).collect()
    }

    fn classes<'a>(set: &[&'a str]) -> BTreeSet<&'a str> {
        set.iter().copied().collect()
    }

    #[test]
    fn subsumption_declared_facts_and_nothing_else() {
        // Reflexivity, including for `unknown` (idempotence, #5999
        // §7 invariant 8, needs unknown ≼ unknown).
        for class in [
            CLASS_CHAT_READ,
            CLASS_UNKNOWN,
            CLASS_FS_SANDBOX,
            CLASS_NET_OUT,
        ] {
            assert!(subsumes(class, class), "{class}");
        }
        // cap.none is covered by everything.
        assert!(subsumes(CLASS_CHAT_READ, CLASS_NONE));
        assert!(subsumes(CLASS_UNKNOWN, CLASS_NONE));
        // The two declared cross-class facts.
        assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
        assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
        assert!(subsumes(CLASS_NET_OUT, "net.host.example.com"));
        assert!(!subsumes("net.host.example.com", CLASS_NET_OUT));
        assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        // #13004 §5: raw audio out covers on-device transcription.
        assert!(subsumes(
            CLASS_DEVICE_MICROPHONE_CAPTURE,
            CLASS_DEVICE_MICROPHONE
        ));
        assert!(!subsumes(
            CLASS_DEVICE_MICROPHONE,
            CLASS_DEVICE_MICROPHONE_CAPTURE
        ));
        // #13004 §7: every other pair among the new classes and their
        // neighbours is incomparable, in both directions.
        for (a, b) in [
            (CLASS_WORLD_STORAGE, CLASS_WORLD_RECORDS),
            (CLASS_WORLD_NOTIFY, CLASS_CHAT_WRITE),
            (CLASS_DEVICE_FORM, CLASS_DEVICE_SCREEN),
            (CLASS_DEVICE_SPEAKER, CLASS_DEVICE_SCREEN),
            (CLASS_DEVICE_SPEAKER, CLASS_DEVICE_NOTIFY),
            (CLASS_DEVICE_NOTIFY, CLASS_WORLD_NOTIFY),
            (CLASS_FS_READ_SELECTED, CLASS_FS_READ_ARBITRARY),
            (CLASS_FS_READ_SELECTED, CLASS_FS_SANDBOX),
        ] {
            assert!(!subsumes(a, b), "{a} must not cover {b}");
            assert!(!subsumes(b, a), "{b} must not cover {a}");
        }
        // Incomparable pairs: no collapse from a shared prefix.
        assert!(!subsumes(CLASS_CHAT_WRITE, CLASS_CHAT_READ));
        assert!(!subsumes(CLASS_CHAT_READ, CLASS_CHAT_WRITE));
        assert!(!subsumes(CLASS_DEVICE_SCREEN, CLASS_DEVICE_KEYBOARD));
        assert!(!subsumes(CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_SCREEN));
        assert!(!subsumes(CLASS_WORLD_PRESENCE, CLASS_CHAT_READ));
        // `unknown` is subsumed by nothing else and subsumes nothing
        // else (#5999 §2.4).
        assert!(!subsumes(CLASS_FS_READ_ARBITRARY, CLASS_UNKNOWN));
        assert!(!subsumes(CLASS_NET_OUT, CLASS_UNKNOWN));
        assert!(!subsumes(CLASS_UNKNOWN, CLASS_CHAT_READ));
    }

    #[test]
    fn maximal_drops_classes_a_broader_class_covers() {
        let set = classes(&[CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY, CLASS_CHAT_READ]);
        assert_eq!(
            maximal_classes(&set),
            classes(&[CLASS_FS_READ_ARBITRARY, CLASS_CHAT_READ])
        );
        // `unknown` is never dropped by another class.
        let set = classes(&[CLASS_UNKNOWN, CLASS_FS_READ_ARBITRARY]);
        assert_eq!(maximal_classes(&set), set);
    }

    #[test]
    fn message_set_maps_names_to_classes_and_collapses_within_a_class() {
        // loc.position and loc.watch are both device.location: the
        // second name adds no message (#5999 §3.2 rule 1).
        let set = message_set(
            &PROVIDER_REGISTRY,
            &names(&["loc.position", "loc.watch", "chat.say"]),
            &BTreeSet::new(),
        );
        assert_eq!(set, classes(&[CLASS_DEVICE_LOCATION, CLASS_CHAT_WRITE]));
    }

    #[test]
    fn message_set_drops_messageless_and_excludes_optional() {
        // time.now is cap.none: messageless additions are silent
        // (#5999 §4 rule 5).
        let set = message_set(
            &PROVIDER_REGISTRY,
            &names(&["time.now", "chat.history"]),
            &BTreeSet::new(),
        );
        assert_eq!(set, classes(&[CLASS_CHAT_READ]));
        // An optional capability produces no class in N (#5999 §4
        // rule 6).
        let set = message_set(
            &PROVIDER_REGISTRY,
            &names(&["chat.say", "chat.history"]),
            &names(&["chat.say"]),
        );
        assert_eq!(set, classes(&[CLASS_CHAT_READ]));
    }

    #[test]
    fn message_set_fails_closed_on_unknown_names() {
        let set = message_set(
            &PROVIDER_REGISTRY,
            &names(&["no.such.capability"]),
            &BTreeSet::new(),
        );
        assert_eq!(set, classes(&[CLASS_UNKNOWN]));
    }

    #[test]
    fn message_set_expands_star_as_the_ledger_would() {
        let set = message_set(&PROVIDER_REGISTRY, &names(&["*"]), &BTreeSet::new());
        // Every non-sensor catalog class is reached, including
        // net.out via http.fetch and the #13004 classes. Since #13004
        // assigned every registered name a class, `*` no longer
        // reaches `unknown`.
        for expected in [
            CLASS_CHAT_READ,
            CLASS_CHAT_WRITE,
            CLASS_WORLD_PRESENCE,
            CLASS_WORLD_RECORDS,
            CLASS_WORLD_SCHEDULE,
            CLASS_DEVICE_SCREEN,
            CLASS_DEVICE_KEYBOARD,
            CLASS_NET_OUT,
            CLASS_WORLD_STORAGE,
            CLASS_WORLD_NOTIFY,
            CLASS_DEVICE_FORM,
            CLASS_DEVICE_SPEAKER,
            CLASS_FS_READ_SELECTED,
            CLASS_DEVICE_NOTIFY,
            CLASS_FS_SANDBOX,
            CLASS_LAYOUT_PAGES,
            CLASS_LAYOUT_INTEGRATE,
            CLASS_EXEC_PYTHON,
            CLASS_APP_IPC,
            CLASS_WORLD_PORTAL,
            CLASS_STREAM_WRITE,
            CLASS_DEVICE_CLIPBOARD_READ,
            CLASS_DEVICE_CLIPBOARD_WRITE,
        ] {
            assert!(set.contains(expected), "{expected}");
        }
        assert!(!set.contains(CLASS_UNKNOWN));
        // layout.page is subsumed by layout.pages under maximalisation.
        assert!(!set.contains(CLASS_LAYOUT_PAGE));
        // Sensor caps are not reached by `*`: device.location, the
        // two microphone classes, and Tier 3 layout.background need
        // an explicit entry, exactly as in the ledger.
        assert!(!set.contains(CLASS_DEVICE_LOCATION));
        assert!(!set.contains(CLASS_DEVICE_MICROPHONE));
        assert!(!set.contains(CLASS_DEVICE_MICROPHONE_CAPTURE));
        assert!(!set.contains(CLASS_LAYOUT_BACKGROUND));
    }

    #[test]
    fn layout_introspection_tier_subsumption_escalation_and_narrowing() {
        // Reflexivity and chain: cap.none ≼ layout.page ≼ layout.pages ≼ layout.background.
        assert!(subsumes(CLASS_LAYOUT_PAGE, CLASS_NONE));
        assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));

        // Never reversed.
        assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES));
        assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));
        assert!(!subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_BACKGROUND));

        // New incomparable pairs stay incomparable in both directions.
        for (a, b) in [
            (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE),
            (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGES),
            (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_BACKGROUND),
            (CLASS_DEVICE_CLIPBOARD_READ, CLASS_DEVICE_CLIPBOARD_WRITE),
            (CLASS_STREAM_WRITE, CLASS_CHAT_WRITE),
            (CLASS_WORLD_PORTAL, CLASS_APP_IPC),
        ] {
            assert!(!subsumes(a, b), "{a} must not cover {b}");
            assert!(!subsumes(b, a), "{b} must not cover {a}");
        }

        // Tier 0 (layout.self) is messageless.
        let t0 = message_set(
            &PROVIDER_REGISTRY,
            &names(&["layout.self", "embed.slot"]),
            &BTreeSet::new(),
        );
        assert!(t0.is_empty());

        // Tier 1 -> Tier 2 -> Tier 3 escalations each trigger.
        let t1 = message_set(
            &PROVIDER_REGISTRY,
            &names(&["layout.inspect.page"]),
            &BTreeSet::new(),
        );
        let t2 = message_set(
            &PROVIDER_REGISTRY,
            &names(&["layout.inspect.page", "layout.inspect.pages"]),
            &BTreeSet::new(),
        );
        let t3 = message_set(
            &PROVIDER_REGISTRY,
            &names(&[
                "layout.inspect.page",
                "layout.inspect.pages",
                "layout.inspect.background",
            ]),
            &BTreeSet::new(),
        );
        assert_eq!(t1, classes(&[CLASS_LAYOUT_PAGE]));
        assert_eq!(t2, classes(&[CLASS_LAYOUT_PAGES]));
        assert_eq!(t3, classes(&[CLASS_LAYOUT_BACKGROUND]));

        let up_1_2 = compare(&t1, &t2);
        assert!(up_1_2.triggers());
        assert_eq!(up_1_2.new_classes, [CLASS_LAYOUT_PAGES]);

        let up_1_3 = compare(&t1, &t3);
        assert!(up_1_3.triggers());
        assert_eq!(up_1_3.new_classes, [CLASS_LAYOUT_BACKGROUND]);

        let up_2_3 = compare(&t2, &t3);
        assert!(up_2_3.triggers());
        assert_eq!(up_2_3.new_classes, [CLASS_LAYOUT_BACKGROUND]);

        // Narrowing from Tier 3 down to Tier 2, Tier 1, or Tier 0 is silent.
        assert!(!compare(&t3, &t2).triggers());
        assert!(!compare(&t3, &t1).triggers());
        assert!(!compare(&t3, &t0).triggers());
        assert!(!compare(&t2, &t1).triggers());
    }

    #[test]
    fn compare_names_exactly_the_uncovered_classes() {
        let baseline = classes(&[CLASS_CHAT_READ, CLASS_FS_READ_ARBITRARY]);
        let new = classes(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_FS_SANDBOX]);
        let diff = compare(&baseline, &new);
        // fs.sandbox is covered by the accepted fs.read.arbitrary
        // (§3.2 rule 2); only chat.write is new.
        assert!(diff.triggers());
        assert_eq!(diff.new_classes, [CLASS_CHAT_WRITE]);
    }

    #[test]
    fn microphone_capture_covers_transcription_never_the_reverse() {
        // #13004 §5: adding speech.capture to a baseline that accepted
        // transcription is the text → raw-audio escalation and must
        // trigger; adding transcription under accepted capture is
        // silent.
        let set = message_set(
            &PROVIDER_REGISTRY,
            &names(&["speech.transcribe", "speech.capture"]),
            &BTreeSet::new(),
        );
        assert_eq!(set, classes(&[CLASS_DEVICE_MICROPHONE_CAPTURE]));
        let escalation = compare(
            &classes(&[CLASS_DEVICE_MICROPHONE]),
            &classes(&[CLASS_DEVICE_MICROPHONE_CAPTURE]),
        );
        assert!(escalation.triggers());
        assert_eq!(escalation.new_classes, [CLASS_DEVICE_MICROPHONE_CAPTURE]);
        let narrowing = compare(
            &classes(&[CLASS_DEVICE_MICROPHONE_CAPTURE]),
            &classes(&[CLASS_DEVICE_MICROPHONE]),
        );
        assert!(!narrowing.triggers());
    }

    #[test]
    fn storage_writes_are_new_under_a_records_baseline() {
        // #13004 §1: a baseline that accepted world.records (reads)
        // does not silently gain write authority.
        let baseline = message_set(
            &PROVIDER_REGISTRY,
            &names(&["records.read"]),
            &BTreeSet::new(),
        );
        let reads = message_set(
            &PROVIDER_REGISTRY,
            &names(&["records.read", "kv.get", "blob.get"]),
            &BTreeSet::new(),
        );
        assert!(!compare(&baseline, &reads).triggers());
        let writes = message_set(
            &PROVIDER_REGISTRY,
            &names(&["records.read", "kv.set"]),
            &BTreeSet::new(),
        );
        let diff = compare(&baseline, &writes);
        assert!(diff.triggers());
        assert_eq!(diff.new_classes, [CLASS_WORLD_STORAGE]);
    }

    #[test]
    fn uncomputable_comparison_triggers_with_unknown() {
        let diff = uncomputable_diff();
        assert!(diff.triggers());
        assert_eq!(diff.new_classes, [CLASS_UNKNOWN]);
    }

    #[test]
    fn table_split_makes_the_split_out_class_new() {
        // #5999 §7 invariant 9, split direction: a baseline recorded
        // when only device.location existed; a newer table splits
        // out device.location.precise, which is new and triggers.
        let baseline = classes(&[CLASS_DEVICE_LOCATION]);
        let new = classes(&[CLASS_DEVICE_LOCATION, "device.location.precise"]);
        let diff = compare(&baseline, &new);
        assert!(diff.triggers());
        assert_eq!(diff.new_classes, ["device.location.precise"]);
    }

    /// The class vocabulary the property tests range over: the
    /// shipped table, one per-host class, and `unknown` (#5999 §7:
    /// the state space is `(B, N, ≼)` over a small class vocabulary,
    /// decidable without a host).
    fn class_vocabulary() -> Vec<&'static str> {
        let mut vocab: Vec<&'static str> =
            crate::cap_class::CAP_CLASSES.iter().map(|c| c.id).collect();
        vocab.push("net.host.example.com");
        vocab
    }

    mod property {
        use super::*;
        use proptest::prelude::*;

        fn class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
            let vocab = class_vocabulary();
            proptest::collection::btree_set(proptest::sample::select(vocab), 0..=5)
        }

        proptest! {
            /// Oracle: #5999 §7 invariant 1 (class-set determined) —
            /// the verdict depends only on the message sets: maximal-
            /// ising either side never changes whether it triggers,
            /// and maximalising the baseline never changes which
            /// classes are named new.
            #[test]
            fn verdict_depends_only_on_the_message_sets(
                b in class_set(),
                n in class_set(),
            ) {
                let diff = compare(&b, &n);
                let maximal_diff = compare(&maximal_classes(&b), &maximal_classes(&n));
                prop_assert_eq!(diff.triggers(), maximal_diff.triggers());
                prop_assert_eq!(
                    compare(&maximal_classes(&b), &n).new_classes,
                    diff.new_classes
                );
            }

            /// Oracle: #5999 §7 invariant 2 (monotone in acceptance)
            /// — widening the baseline can only remove classes from
            /// the new set, never add one: accepting can only silence.
            #[test]
            fn accepting_more_never_adds_new_classes(
                b in class_set(),
                extra in class_set(),
                n in class_set(),
            ) {
                let widened: BTreeSet<&str> = b.union(&extra).copied().collect();
                let before: BTreeSet<String> =
                    compare(&b, &n).new_classes.into_iter().collect();
                let after: BTreeSet<String> =
                    compare(&widened, &n).new_classes.into_iter().collect();
                prop_assert!(after.is_subset(&before));
            }

            /// Oracle: #5999 §7 invariant 3 (never trigger on
            /// shrink) — a new set contained in the baseline is
            /// always silent.
            #[test]
            fn a_subset_never_triggers(b in class_set(), n in class_set()) {
                let shrunk: BTreeSet<&str> = n.intersection(&b).copied().collect();
                prop_assert!(!compare(&b, &shrunk).triggers());
            }

            /// Oracle: #5999 §7 invariant 4 (fail-closed) — `unknown`
            /// in the new set triggers whenever the baseline does not
            /// itself carry `unknown`, and is named in the diff.
            #[test]
            fn unknown_is_new_unless_the_baseline_carries_it(
                b in class_set(),
                n in class_set(),
            ) {
                let mut with_unknown = n.clone();
                with_unknown.insert(CLASS_UNKNOWN);
                let diff = compare(&b, &with_unknown);
                if b.contains(CLASS_UNKNOWN) {
                    prop_assert!(!diff.new_classes.iter().any(|c| c == CLASS_UNKNOWN));
                } else {
                    prop_assert!(diff.triggers());
                    prop_assert!(diff.new_classes.iter().any(|c| c == CLASS_UNKNOWN));
                }
            }

            /// Oracle: #5999 §7 invariant 5 (set semantics) — the
            /// order the raw lists were built in is irrelevant.
            #[test]
            fn construction_order_is_irrelevant(
                b_list in proptest::collection::vec(
                    proptest::sample::select(class_vocabulary()), 0..=8),
                n_list in proptest::collection::vec(
                    proptest::sample::select(class_vocabulary()), 0..=8),
            ) {
                let b: BTreeSet<&str> = b_list.iter().copied().collect();
                let n: BTreeSet<&str> = n_list.iter().copied().collect();
                let b_rev: BTreeSet<&str> = b_list.iter().rev().copied().collect();
                let n_rev: BTreeSet<&str> = n_list.iter().rev().copied().collect();
                prop_assert_eq!(compare(&b, &n), compare(&b_rev, &n_rev));
            }

            /// Oracle: #5999 §7 invariant 8 (idempotent) — comparing
            /// a state against itself is silent, and accepting the
            /// new set makes re-comparing it silent.
            #[test]
            fn comparing_a_state_against_itself_is_silent(
                b in class_set(),
                n in class_set(),
            ) {
                prop_assert!(!compare(&b, &b).triggers());
                prop_assert!(!compare(&n, &n).triggers());
            }

            /// Oracle: #5999 §7 invariant 9 (table-change safety),
            /// silent direction — a recomputation whose new set is
            /// covered by the baseline recorded under the older
            /// table stays silent; only a class the baseline does
            /// not cover can trigger (the split direction is the
            /// unit test above).
            #[test]
            fn covered_recomputation_stays_silent(
                b in class_set(),
                n in class_set(),
            ) {
                let covered: BTreeSet<&str> = n
                    .iter()
                    .copied()
                    .filter(|c| covered_by(&b, c))
                    .collect();
                prop_assert!(!compare(&b, &covered).triggers());
            }
        }
    }

    #[test]
    fn cap_diff_query_helpers_report_silence_counts_and_unknowns() {
        let silent = compare(&classes(&[CLASS_CHAT_READ]), &classes(&[CLASS_CHAT_READ]));
        assert!(silent.is_silent());
        assert!(!silent.triggers());
        assert_eq!(silent.len(), 0);
        assert!(!silent.contains(CLASS_CHAT_READ));
        assert!(!silent.has_unknown());

        let changed = compare(
            &classes(&[CLASS_CHAT_READ]),
            &classes(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION]),
        );
        assert!(!changed.is_silent());
        assert!(changed.triggers());
        assert_eq!(changed.len(), 2);
        assert!(changed.contains(CLASS_CHAT_WRITE));
        assert!(changed.contains(CLASS_DEVICE_LOCATION));
        assert!(!changed.has_unknown());

        let uncomputable = uncomputable_diff();
        assert!(uncomputable.triggers());
        assert!(!uncomputable.is_silent());
        assert_eq!(uncomputable.len(), 1);
        assert!(uncomputable.has_unknown());
    }

    #[test]
    fn net_out_does_not_subsume_malformed_whitespace_control_or_wildcard_hosts() {
        assert!(subsumes(CLASS_NET_OUT, "net.host.api.example.com"));
        for malformed in [
            "net.host.",
            "net.host. ",
            "net.host.*",
            "net.host.*.example.com",
            "net.host.bad host",
            "net.host.evil\n.example.com",
            "net.host.evil\u{0085}.example.com",
        ] {
            assert!(
                !subsumes(CLASS_NET_OUT, malformed),
                "net.out must not subsume malformed host class {malformed:?}"
            );
            let baseline = classes(&[CLASS_NET_OUT]);
            let new = classes(&[malformed]);
            assert!(compare(&baseline, &new).triggers());
        }
    }
}
