//! Cross-module property-based tests for `cap_diff` and `surface_host`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T15:45:07Z
//! - Run timestamp (America/Chicago): 2026-12-27T09:45:07-06:00
//! - Randomization seed: Gemini|2026-12-27T15:45:07Z|2026-12-27T09:45:07-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::surface_host::SurfaceHost;
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, SurfaceActor, WorkSurfaces,
};
use proptest::prelude::*;

const CLASSES: &[&str] = &[
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_NET_OUT,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_UNKNOWN,
];

fn subset_from_mask(mask: u8) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for (idx, class) in CLASSES.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            out.insert(*class);
        }
    }
    out
}

proptest! {
    #[test]
    fn cap_diff_subsumption_idempotence_monotonicity_and_maximal_classes(
        base_mask in any::<u8>(),
        new_mask in any::<u8>(),
        host_suffix in "[a-z0-9]{1,10}",
    ) {
        let base = subset_from_mask(base_mask);
        let next = subset_from_mask(new_mask);

        // Reflexivity & bottom element (CLASS_NONE).
        for class in CLASSES {
            prop_assert!(subsumes(class, class));
            prop_assert!(subsumes(class, CLASS_NONE));
        }

        // Net-out subsumes any non-empty host-scoped net.host.<host> class, never vice versa.
        let scoped = format!("net.host.{host_suffix}.example");
        prop_assert!(subsumes(CLASS_NET_OUT, &scoped));
        prop_assert!(!subsumes(&scoped, CLASS_NET_OUT));

        // Self-compare is always silent (idempotence).
        let self_diff = compare(&base, &base);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        // Comparing base -> next triggers iff at least one class in `next` is uncovered by `base`.
        let diff = compare(&base, &next);
        let any_uncovered = next.iter().any(|c| !covered_by(&base, c));
        prop_assert_eq!(diff.triggers(), any_uncovered);
        prop_assert_eq!(diff.is_silent(), !any_uncovered);

        // maximal_classes is idempotent and covers every original element.
        let max1 = maximal_classes(&next);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        for c in &next {
            prop_assert!(covered_by(&max1, c));
        }

        // Uncomputable diff always triggers and marks CLASS_UNKNOWN.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
        prop_assert!(uncomp.contains(CLASS_UNKNOWN));
    }

    #[test]
    fn surface_host_serializes_documents_and_gates_escalation_via_cap_diff(
        doc_suffix in "[a-z0-9]{1,10}",
        use_append_only in any::<bool>(),
        escalate_fs in any::<bool>(),
    ) {
        let owner = SurfaceActor::owner("owner");
        let mut surfaces = WorkSurfaces::new("studio");
        let doc_name = format!("doc-{doc_suffix}");
        let model = if use_append_only {
            ConflictModel::AppendOnly
        } else {
            ConflictModel::LastWriterWins
        };
        surfaces
            .define_document(
                &owner,
                DocumentDefinition {
                    name: doc_name.clone(),
                    conflict_model: model,
                    roles: BTreeMap::from([(
                        "participant".to_owned(),
                        DocumentPermissions {
                            read: true,
                            edit: true,
                            review: true,
                        },
                    )]),
                },
                1_800_000_000,
            )
            .unwrap();

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());

        // Cross-module gate: sandbox baseline covers sandbox, while arbitrary read triggers diff.
        let baseline = BTreeSet::from([CLASS_FS_SANDBOX]);
        let proposed = if escalate_fs {
            BTreeSet::from([CLASS_FS_READ_ARBITRARY])
        } else {
            BTreeSet::from([CLASS_FS_SANDBOX])
        };
        let diff = compare(&baseline, &proposed);
        prop_assert_eq!(diff.triggers(), escalate_fs);

        let world_name = host.read(|s| s.world().to_owned());
        prop_assert_eq!(world_name, "studio");
        let recovered = host.into_surfaces();
        prop_assert_eq!(recovered.world(), "studio");
    }
}
