//! Integration tests for `id_caps::cap_diff` covering the subsumption lattice,
//! per-host `net.out` guards, `maximal_classes` collapse, `compare` trigger vs.
//! silent transitions, and fail-closed `uncomputable_diff` handling.
//!
//! Refs #5999, Refs #5959, Refs #12921, Refs #13004.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};

fn set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

#[test]
fn subsumption_lattice_edges_and_anti_symmetry() {
    // Reflexivity and bottom element (cap.none).
    assert!(subsumes(CLASS_FS_SANDBOX, CLASS_FS_SANDBOX));
    assert!(subsumes(CLASS_UNKNOWN, CLASS_UNKNOWN));
    assert!(subsumes(CLASS_FS_SANDBOX, CLASS_NONE));
    assert!(subsumes(CLASS_UNKNOWN, CLASS_NONE));

    // Filesystem and microphone ladders (strictly directional).
    assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
    assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
    assert!(subsumes(
        CLASS_DEVICE_MICROPHONE_CAPTURE,
        CLASS_DEVICE_MICROPHONE
    ));
    assert!(!subsumes(
        CLASS_DEVICE_MICROPHONE,
        CLASS_DEVICE_MICROPHONE_CAPTURE
    ));

    // 4-tier layout introspection ladder including transitivity.
    assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
    assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES));
    assert!(!subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_BACKGROUND));

    // Per-host net.out subsumption rejects empty, wildcard, whitespace, and control hosts.
    assert!(subsumes(CLASS_NET_OUT, "net.host.api.example.com"));
    assert!(!subsumes("net.host.api.example.com", CLASS_NET_OUT));
    assert!(!subsumes(CLASS_NET_OUT, "net.host."));
    assert!(!subsumes(CLASS_NET_OUT, "net.host.*.example.com"));
    assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));
    assert!(!subsumes(CLASS_NET_OUT, "net.host.bad\nhost"));

    // Unknown is incomparable with every distinct non-none class.
    assert!(!subsumes(CLASS_NET_OUT, CLASS_UNKNOWN));
    assert!(!subsumes(CLASS_UNKNOWN, CLASS_NET_OUT));
    // Shared prefix never implies subsumption.
    assert!(!subsumes("chat.write", "chat.read"));
    assert!(!subsumes("chat.read", "chat.write"));
}

#[test]
fn maximal_classes_collapses_subsumed_entries_and_preserves_incomparables() {
    let raw = set(&[
        CLASS_FS_SANDBOX,
        CLASS_FS_READ_ARBITRARY,
        CLASS_LAYOUT_PAGE,
        CLASS_LAYOUT_PAGES,
        CLASS_LAYOUT_BACKGROUND,
        "net.host.a.example",
        CLASS_NET_OUT,
        "chat.read",
    ]);
    let max = maximal_classes(&raw);
    assert_eq!(
        max,
        set(&[
            CLASS_FS_READ_ARBITRARY,
            CLASS_LAYOUT_BACKGROUND,
            CLASS_NET_OUT,
            "chat.read",
        ])
    );
}

#[test]
fn compare_is_silent_when_covered_and_triggers_in_sorted_order_when_widened() {
    let baseline = set(&[CLASS_FS_READ_ARBITRARY, CLASS_NET_OUT]);
    let narrowed = set(&[CLASS_FS_SANDBOX, "net.host.cdn.example"]);
    assert!(covered_by(&baseline, CLASS_FS_SANDBOX));
    assert!(covered_by(&baseline, "net.host.cdn.example"));

    let silent = compare(&baseline, &narrowed);
    assert!(silent.is_silent());
    assert!(!silent.triggers());
    assert_eq!(silent.len(), 0);
    assert!(!silent.has_unknown());

    let widened = set(&[
        CLASS_FS_SANDBOX,
        CLASS_DEVICE_MICROPHONE_CAPTURE,
        CLASS_LAYOUT_BACKGROUND,
        CLASS_UNKNOWN,
    ]);
    let diff = compare(&baseline, &widened);
    assert!(diff.triggers());
    assert!(!diff.is_silent());
    assert_eq!(diff.len(), 3);
    assert!(diff.contains(CLASS_DEVICE_MICROPHONE_CAPTURE));
    assert!(diff.contains(CLASS_LAYOUT_BACKGROUND));
    assert!(diff.has_unknown());
    assert!(!diff.contains(CLASS_FS_SANDBOX));
}

#[test]
fn uncomputable_diff_fails_closed_with_unknown() {
    let diff = uncomputable_diff();
    assert!(diff.triggers());
    assert!(!diff.is_silent());
    assert_eq!(diff.len(), 1);
    assert!(diff.has_unknown());
    assert_eq!(diff.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
}
