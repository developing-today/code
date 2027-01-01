//! Property-based tests for `id_caps::lock_diff` and `id_caps::library_resolution`.

use std::collections::BTreeMap;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionRefusal, UrlPinError,
    resolve_import, resolve_import_with_url_bytes,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

struct EmptyRegistry;

impl ManifestRegistry for EmptyRegistry {
    fn entry(&self, _manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        None
    }
}

fn build_locks(spec: &[Option<bool>; 5]) -> DomainLocks {
    let mut map = BTreeMap::new();
    for (idx, opt) in spec.iter().enumerate() {
        if let Some(val) = opt {
            map.insert(Verb::ALL[idx], LockExpr::Const(*val));
        }
    }
    map
}

proptest! {
    #[test]
    fn prop_diff_locks_reflexive_and_symmetric(
        before_spec in prop::array::uniform5(proptest::option::of(any::<bool>())),
        after_spec in prop::array::uniform5(proptest::option::of(any::<bool>())),
    ) {
        let before = build_locks(&before_spec);
        let after = build_locks(&after_spec);

        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fn1, depth: fd1, .. },
                    LockChange::Removed { nodes: rn1, depth: rd1, .. },
                ) | (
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
                }
                _ => prop_assert!(false, "mismatched forward/reverse lock change variants"),
            }
        }
    }

    #[test]
    fn prop_assess_effect_symmetry_and_lock_or_pass_default(
        before_spec in prop::array::uniform5(proptest::option::of(any::<bool>())),
        after_spec in prop::array::uniform5(proptest::option::of(any::<bool>())),
        verb_idx in 0usize..5,
        probe_count in 0usize..6,
    ) {
        let before = build_locks(&before_spec);
        let after = build_locks(&after_spec);
        let verb = Verb::ALL[verb_idx];
        let probes: Vec<AdmissionFacts> = (0..probe_count)
            .map(|i| AdmissionFacts {
                agent: [i as u8; 32],
                ..AdmissionFacts::default()
            })
            .collect();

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
        prop_assert_eq!(fwd.is_neutral(), fwd == LockEffect::Neutral);
        prop_assert!(!fwd.as_str().is_empty());

        let empty = DomainLocks::new();
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
    }

    #[test]
    fn prop_resolve_import_unknown_manifest_and_url_pin_errors(
        world in "[a-z][a-z0-9_-]{0,12}",
        lib_name in "[a-z][a-z0-9_-]{0,12}",
        version in "[0-9]\\.[0-9]\\.[0-9]",
        hash in "[a-f0-9]{8,24}",
        payload in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let registry = EmptyRegistry;
        let reg_req = ImportRequest {
            importing_world: world.clone(),
            library_name: lib_name.clone(),
            library_version: version.clone(),
            manifest_hash: hash.clone(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&registry, &reg_req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert_eq!(rec.closure_len(), 0);
        prop_assert_eq!(
            rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest { hash: hash.clone() })
        );
        prop_assert_eq!(
            resolve_import_with_url_bytes(&registry, &reg_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        let url_req = ImportRequest {
            importing_world: world,
            library_name: lib_name,
            library_version: version,
            manifest_hash: hash,
            source: ImportSource::Url {
                url: "https://example.com/lib.tar".to_owned(),
            },
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&registry, &url_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );
    }
}
