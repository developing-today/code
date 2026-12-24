//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::cap_diff`.
//!
//! Covers:
//! - Partial-order laws (`subsumes`: reflexivity, antisymmetry, transitivity)
//!   across all 31 shipped `CAP_CLASSES` plus per-host `net.host.<name>`
//! - Exact declared subsumption ladders (`fs.sandbox ≼ fs.read.arbitrary`,
//!   `device.microphone ≼ device.microphone.capture`,
//!   `cap.none ≼ layout.page ≼ layout.pages ≼ layout.background`,
//!   `net.host.<name> ≼ net.out`) and explicit incomparability pairs
//! - `maximal_classes` idempotence and absorption
//! - `message_set`: `cap.none` removal, `optional` exclusion, `*` expansion
//!   excluding sensor caps (`is_sensor_cap`), fail-closed `unknown` for
//!   unregistered names, and maximalization
//! - `compare` and `uncomputable_diff` trigger and sorting contracts
//! - `proptest!` algebraic invariants over arbitrary class subsets

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_CLIPBOARD_READ,
    CLASS_DEVICE_CLIPBOARD_WRITE, CLASS_DEVICE_LOCATION, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY, CLASS_FS_READ_SELECTED,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_RECORDS,
    CLASS_WORLD_STORAGE,
};
use id_caps::cap_diff::{
    CapDiff, compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, is_sensor_cap};
use proptest::prelude::*;

fn owned_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().copied().map(ToOwned::to_owned).collect()
}

fn ref_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

#[test]
fn subsumes_is_a_partial_order_over_shipped_classes_and_per_host_net() {
    let mut domain: Vec<&str> = CAP_CLASSES.iter().map(|c| c.id).collect();
    domain.push("net.host.api.example.com");
    domain.push("net.host.cdn.example.com");

    // Reflexivity & bottom element (cap.none).
    for &c in &domain {
        assert!(subsumes(c, c), "reflexivity failed for {c}");
        assert!(subsumes(c, CLASS_NONE), "cap.none bottom failed for {c}");
        if c != CLASS_NONE {
            assert!(!subsumes(CLASS_NONE, c), "cap.none must not subsume {c}");
        }
    }

    // Antisymmetry and transitivity across every triple in the domain.
    for &a in &domain {
        for &b in &domain {
            if a != b {
                assert!(
                    !(subsumes(a, b) && subsumes(b, a)),
                    "antisymmetry violated for ({a}, {b})"
                );
            }
            for &c in &domain {
                if subsumes(a, b) && subsumes(b, c) {
                    assert!(subsumes(a, c), "transitivity violated for ({a}, {b}, {c})");
                }
            }
        }
    }

    // Declared strict subsumption edges.
    for (broad, narrow) in [
        (CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX),
        (CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_MICROPHONE),
        (CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE),
        (CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES),
        (CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE),
        (CLASS_NET_OUT, "net.host.api.example.com"),
    ] {
        assert!(subsumes(broad, narrow), "{broad} must subsume {narrow}");
        assert!(
            !subsumes(narrow, broad),
            "{narrow} must not subsume {broad}"
        );
    }

    // Empty per-host suffix is not subsumed by net.out.
    assert!(!subsumes(CLASS_NET_OUT, "net.host."));

    // Explicit incomparability pairs (no prefix/scope/kind guessing).
    for (lhs, rhs) in [
        (CLASS_CHAT_READ, CLASS_CHAT_WRITE),
        (CLASS_DEVICE_CLIPBOARD_READ, CLASS_DEVICE_CLIPBOARD_WRITE),
        (CLASS_WORLD_RECORDS, CLASS_WORLD_STORAGE),
        (CLASS_FS_READ_SELECTED, CLASS_FS_SANDBOX),
        (CLASS_FS_READ_SELECTED, CLASS_FS_READ_ARBITRARY),
        (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE),
        (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGES),
        (CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_BACKGROUND),
        (CLASS_UNKNOWN, CLASS_NET_OUT),
        (CLASS_UNKNOWN, CLASS_FS_READ_ARBITRARY),
    ] {
        assert!(!subsumes(lhs, rhs), "{lhs} must not subsume {rhs}");
        assert!(!subsumes(rhs, lhs), "{rhs} must not subsume {lhs}");
    }
}

#[test]
fn message_set_drops_none_excludes_optional_expands_wildcard_without_sensors_and_maximalizes() {
    // cap.none-only names produce an empty message set.
    let none_only = message_set(
        &PROVIDER_REGISTRY,
        &owned_set(&["time.now", "random.u64", "world.info", "layout.self"]),
        &BTreeSet::new(),
    );
    assert!(none_only.is_empty());

    // Optional names are excluded before class computation.
    let with_optional = message_set(
        &PROVIDER_REGISTRY,
        &owned_set(&["http.fetch", "chat.say"]),
        &owned_set(&["http.fetch"]),
    );
    assert_eq!(with_optional, ref_set(&[CLASS_CHAT_WRITE]));

    // Subsumption ladder maximalizes to the broadest member.
    let ladder = message_set(
        &PROVIDER_REGISTRY,
        &owned_set(&[
            "layout.inspect.page",
            "layout.inspect.pages",
            "layout.inspect.background",
            "speech.transcribe",
            "speech.capture",
        ]),
        &BTreeSet::new(),
    );
    assert_eq!(
        ladder,
        ref_set(&[CLASS_LAYOUT_BACKGROUND, CLASS_DEVICE_MICROPHONE_CAPTURE])
    );

    // Unregistered name fails closed to CLASS_UNKNOWN.
    let unknown = message_set(
        &PROVIDER_REGISTRY,
        &owned_set(&["future.unregistered.cap"]),
        &BTreeSet::new(),
    );
    assert_eq!(unknown, ref_set(&[CLASS_UNKNOWN]));

    // Wildcard `*` excludes sensor capabilities (e.g. loc.position, speech.capture, layout.inspect.background).
    let wildcard_msgs = message_set(&PROVIDER_REGISTRY, &owned_set(&["*"]), &BTreeSet::new());
    assert!(!wildcard_msgs.contains(CLASS_NONE));
    assert!(!wildcard_msgs.contains(CLASS_DEVICE_LOCATION));
    assert!(!wildcard_msgs.contains(CLASS_DEVICE_MICROPHONE_CAPTURE));
    assert!(!wildcard_msgs.contains(CLASS_LAYOUT_BACKGROUND));
    assert!(wildcard_msgs.contains(CLASS_NET_OUT));
    assert!(wildcard_msgs.contains(CLASS_CHAT_WRITE));
    for entry in PROVIDER_REGISTRY.entries() {
        if !is_sensor_cap(entry.name) && entry.class != CLASS_NONE {
            assert!(
                covered_by(&wildcard_msgs, entry.class),
                "wildcard must cover non-sensor provider {} (class {})",
                entry.name,
                entry.class
            );
        }
    }
}

#[test]
fn compare_and_uncomputable_diff_enforce_trigger_silence_and_sorted_output() {
    // Broader baseline covers narrower new class -> silent.
    let broad = ref_set(&[CLASS_LAYOUT_BACKGROUND, CLASS_NET_OUT]);
    let narrow = ref_set(&[CLASS_LAYOUT_PAGE, "net.host.api.example.com"]);
    let silent: CapDiff = compare(&broad, &narrow);
    assert!(!silent.triggers());
    assert!(silent.new_classes.is_empty());

    // Uncovered classes trigger in deterministic sorted order.
    let baseline = ref_set(&[CLASS_CHAT_READ]);
    let new = ref_set(&[
        CLASS_NET_OUT,
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
        CLASS_UNKNOWN,
    ]);
    let diff = compare(&baseline, &new);
    assert!(diff.triggers());
    assert_eq!(
        diff.new_classes,
        vec![
            CLASS_CHAT_WRITE.to_owned(),
            CLASS_NET_OUT.to_owned(),
            CLASS_UNKNOWN.to_owned(),
        ]
    );

    // Idempotence: accepting `unknown` silences `unknown` on unchanged reconnect.
    let same_unknown = compare(&ref_set(&[CLASS_UNKNOWN]), &ref_set(&[CLASS_UNKNOWN]));
    assert!(!same_unknown.triggers());

    // Fail-closed uncomputable diff always triggers with single `unknown` class.
    let uncomp = uncomputable_diff();
    assert!(uncomp.triggers());
    assert_eq!(uncomp.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
}

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

fn class_subset_strategy() -> impl Strategy<Value = BTreeSet<&'static str>> {
    prop::collection::btree_set(prop::sample::select(SAMPLE_CLASSES.to_vec()), 0..=8)
}

proptest! {
    #[test]
    fn prop_maximal_classes_is_idempotent_and_preserves_coverage(
        set in class_subset_strategy()
    ) {
        let max1 = maximal_classes(&set);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        prop_assert!(max1.is_subset(&set));

        // Every original element is covered by maximal_classes(&set).
        for &c in &set {
            prop_assert!(covered_by(&max1, c));
        }
        // No distinct pair in maximal_classes subsumes the other.
        for &a in &max1 {
            for &b in &max1 {
                if a != b {
                    prop_assert!(!subsumes(a, b));
                }
            }
        }
    }

    #[test]
    fn prop_compare_reflexive_silent_and_exact_uncovered_filter(
        baseline in class_subset_strategy(),
        new in class_subset_strategy(),
    ) {
        // Reflexivity: comparing a set with itself never triggers.
        prop_assert!(!compare(&baseline, &baseline).triggers());

        // Exact uncovered filter, sorted, deduplicated.
        let diff = compare(&baseline, &new);
        let expected: Vec<String> = new
            .iter()
            .copied()
            .filter(|c| !covered_by(&baseline, c))
            .map(ToOwned::to_owned)
            .collect();
        prop_assert_eq!(&diff.new_classes, &expected);
        prop_assert_eq!(diff.triggers(), !expected.is_empty());
    }
}
