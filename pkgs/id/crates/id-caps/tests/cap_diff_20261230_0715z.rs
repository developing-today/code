//! Integration tests for `id_caps::cap_diff` subsumption lattice,
//! maximalisation, message-set computation, and fail-closed diffing (Refs #12921).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn str_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

fn owned_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().copied().map(ToOwned::to_owned).collect()
}

#[test]
fn subsumes_enforces_declared_lattice_and_rejects_incomparable_or_malformed_hosts() {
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

    // 4-tier layout introspection ladder (transitive).
    assert!(subsumes(CLASS_LAYOUT_PAGE, CLASS_NONE));
    assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
    assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));

    // Per-host network classes under net.out, rejecting empty, wildcard, or control chars.
    assert!(subsumes(CLASS_NET_OUT, "net.host.api.example.com"));
    assert!(!subsumes(CLASS_NET_OUT, "net.host."));
    assert!(!subsumes(CLASS_NET_OUT, "net.host.*.example.com"));
    assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));
    assert!(!subsumes("net.host.api.example.com", CLASS_NET_OUT));

    // Shared prefix never implies subsumption; unknown is isolated.
    assert!(!subsumes(CLASS_CHAT_READ, CLASS_CHAT_WRITE));
    assert!(!subsumes(CLASS_CHAT_WRITE, CLASS_CHAT_READ));
    assert!(!subsumes(CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_SCREEN));
    assert!(subsumes(CLASS_UNKNOWN, CLASS_UNKNOWN));
    assert!(!subsumes(CLASS_NET_OUT, CLASS_UNKNOWN));
    assert!(!subsumes(CLASS_UNKNOWN, CLASS_CHAT_READ));
}

#[test]
fn maximal_classes_drops_subsumed_narrow_entries_and_keeps_incomparable_peers() {
    let classes = str_set(&[
        CLASS_FS_SANDBOX,
        CLASS_FS_READ_ARBITRARY,
        CLASS_LAYOUT_PAGE,
        CLASS_LAYOUT_PAGES,
        CLASS_LAYOUT_BACKGROUND,
        "net.host.cdn.example.com",
        CLASS_NET_OUT,
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
    ]);
    let maximal = maximal_classes(&classes);
    let expected = str_set(&[
        CLASS_FS_READ_ARBITRARY,
        CLASS_LAYOUT_BACKGROUND,
        CLASS_NET_OUT,
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
    ]);
    assert_eq!(maximal, expected);
}

#[test]
fn compare_is_silent_when_covered_and_triggers_in_sorted_order_when_uncovered() {
    let baseline = str_set(&[
        CLASS_FS_READ_ARBITRARY,
        CLASS_NET_OUT,
        CLASS_LAYOUT_BACKGROUND,
    ]);
    assert!(covered_by(&baseline, CLASS_FS_SANDBOX));
    assert!(covered_by(&baseline, "net.host.api.example.com"));
    assert!(covered_by(&baseline, CLASS_LAYOUT_PAGE));
    assert!(!covered_by(&baseline, CLASS_CHAT_WRITE));

    let covered_new = str_set(&[
        CLASS_FS_SANDBOX,
        "net.host.api.example.com",
        CLASS_LAYOUT_PAGES,
    ]);
    let silent = compare(&baseline, &covered_new);
    assert!(silent.is_silent());
    assert!(!silent.triggers());
    assert_eq!(silent.len(), 0);
    assert!(!silent.has_unknown());

    let uncovered_new = str_set(&[CLASS_CHAT_WRITE, CLASS_FS_SANDBOX, CLASS_UNKNOWN]);
    let triggered = compare(&baseline, &uncovered_new);
    assert!(triggered.triggers());
    assert!(!triggered.is_silent());
    assert_eq!(triggered.len(), 2);
    assert!(triggered.contains(CLASS_CHAT_WRITE));
    assert!(triggered.has_unknown());
    assert!(!triggered.contains(CLASS_FS_SANDBOX));
}

#[test]
fn message_set_excludes_optional_maps_unknown_fail_closed_and_drops_cap_none() {
    let declared = owned_set(&["UnregisteredCap20261230", "OptionalIgnoredCap"]);
    let optional = owned_set(&["OptionalIgnoredCap"]);
    let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    assert!(msgs.contains(CLASS_UNKNOWN));
    assert!(!msgs.contains(CLASS_NONE));
    assert_eq!(msgs.len(), 1);

    // Optional-only declared set produces an empty message set.
    let only_optional = message_set(&PROVIDER_REGISTRY, &optional, &optional);
    assert!(only_optional.is_empty());
}

#[test]
fn uncomputable_diff_fails_closed_with_unknown_trigger() {
    let diff = uncomputable_diff();
    assert!(diff.triggers());
    assert!(!diff.is_silent());
    assert_eq!(diff.len(), 1);
    assert!(diff.has_unknown());
    assert!(diff.contains(CLASS_UNKNOWN));
}
