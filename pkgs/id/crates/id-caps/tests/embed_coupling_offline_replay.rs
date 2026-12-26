//! Defensive offline-replay verification tests for `id_caps::embed_coupling`.
//!
//! Covers viewport-only vs data-coupled embed classification, host-reducer
//! purity isolation vs lattice join, separate vs union user disclosure,
//! exfiltration warning emission strictly on host-data-carrying channels into
//! egress-capable children, fail-closed admission of unannotated providers
//! (waiver admits without lowering `PurityLevel::UnscopedImpure`), and
//! non-waivable `UncertifiedScan` refusals.
//!
//! Refs #22958.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn profile(names: &[&str]) -> CapabilityProfile {
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(names))
}

#[test]
fn viewport_only_embed_preserves_host_level_and_discloses_separately() {
    let host = profile(&["layout.self", "embed.slot"]);
    let child = profile(&["http.fetch", "Ui"]);

    let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);
    assert_eq!(eval.kind, EmbedKind::ViewportOnly);
    assert_eq!(eval.host_reducer_level, PurityLevel::L1Pure);
    assert_eq!(eval.child_level, PurityLevel::L5FetchImpure);
    assert_eq!(eval.envelope_level, PurityLevel::L5FetchImpure);
    assert_eq!(
        eval.disclosure,
        EmbedDisclosure::Separate {
            host: host.clone(),
            child: child.clone(),
        }
    );
    assert!(eval.exfiltration_warnings.is_empty());
    assert!(eval.unannotated.is_empty());
    assert!(eval.admitted());
}

#[test]
fn coupling_directions_join_levels_and_warn_only_when_host_data_reaches_egress() {
    assert!(CouplingDirection::HostToChild.carries_host_data());
    assert!(!CouplingDirection::ChildToHost.carries_host_data());
    assert!(CouplingDirection::Both.carries_host_data());

    let host = profile(&["layout.self", "kv.get"]);
    let child_egress = profile(&["http.fetch"]);
    let child_pure = profile(&["layout.self"]);

    for (direction, expect_warn) in [
        (CouplingDirection::HostToChild, true),
        (CouplingDirection::ChildToHost, false),
        (CouplingDirection::Both, true),
    ] {
        let channels = [EmbedChannel::new("props.data", direction)];
        let eval = evaluate_embed(
            &host,
            &child_egress,
            &channels,
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );
        assert_eq!(eval.kind, EmbedKind::DataCoupled);
        assert_eq!(eval.host_reducer_level, PurityLevel::L5FetchImpure);
        assert_eq!(eval.envelope_level, PurityLevel::L5FetchImpure);
        assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }));
        assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warn);
        assert!(eval.admitted());
    }

    // Host data sent to a pure child with no egress capabilities emits zero warnings.
    let pure_eval = evaluate_embed(
        &host,
        &child_pure,
        &[EmbedChannel::new(
            "props.data",
            CouplingDirection::HostToChild,
        )],
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(pure_eval.kind, EmbedKind::DataCoupled);
    assert!(pure_eval.exfiltration_warnings.is_empty());
}

#[test]
fn empty_channel_names_are_ignored_and_do_not_escalate_viewport_embed() {
    let host = profile(&["layout.self", "embed.slot"]);
    let child = profile(&["http.fetch"]);
    let channels = [EmbedChannel::new("", CouplingDirection::HostToChild)];

    let eval = evaluate_embed(
        &host,
        &child,
        &channels,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(eval.kind, EmbedKind::ViewportOnly);
    assert_eq!(eval.host_reducer_level, PurityLevel::L1Pure);
    assert!(eval.exfiltration_warnings.is_empty());
    assert!(eval.admitted());
}

#[test]
fn unannotated_providers_fail_closed_until_waived_without_lowering_purity_level() {
    let host = profile(&["layout.self"]);
    let child = profile(&["custom.unregistered.cap"]);

    // Without waiver: refused with UnannotatedProviders.
    let refused = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);
    assert!(!refused.admitted());
    assert_eq!(refused.unannotated, set(&["custom.unregistered.cap"]));
    assert_eq!(refused.child_level, PurityLevel::UnscopedImpure);
    assert_eq!(refused.envelope_level, PurityLevel::UnscopedImpure);
    assert_eq!(
        refused.refusals,
        vec![EmbedRefusal::UnannotatedProviders {
            names: set(&["custom.unregistered.cap"]),
        }]
    );

    // With explicit waiver: admitted, but unannotated set and UnscopedImpure level remain intact.
    let waived = set(&["custom.unregistered.cap"]);
    let admitted = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
    assert!(admitted.admitted());
    assert_eq!(admitted.unannotated, set(&["custom.unregistered.cap"]));
    assert_eq!(admitted.child_level, PurityLevel::UnscopedImpure);
    assert_eq!(admitted.envelope_level, PurityLevel::UnscopedImpure);
}

#[test]
fn uncertified_host_or_child_scans_cannot_be_waived_and_report_both_sides() {
    let mut host = profile(&["layout.self"]);
    host.certified = false;
    let mut child = profile(&["layout.self"]);
    child.certified = false;

    let eval = evaluate_embed(
        &host,
        &child,
        &[],
        &set(&["*", "layout.self"]),
        &PROVIDER_REGISTRY,
    );
    assert!(!eval.admitted());
    assert_eq!(
        eval.refusals,
        vec![
            EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            },
            EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            },
        ]
    );
}

#[test]
fn unannotated_names_helper_filters_registered_capabilities_accurately() {
    let mixed = profile(&[
        "layout.self",
        "http.fetch",
        "vendor.mystery.one",
        "vendor.mystery.two",
    ]);
    let missing = unannotated_names(&mixed, &PROVIDER_REGISTRY);
    assert_eq!(missing, set(&["vendor.mystery.one", "vendor.mystery.two"]));
}
