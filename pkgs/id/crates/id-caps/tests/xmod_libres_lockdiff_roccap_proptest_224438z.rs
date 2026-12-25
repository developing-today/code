//! Cross-module property-based tests for `library_resolution`, `lock_diff`,
//! and `roc_cap_req` (audit batch `2026-12-24T22:44:38Z`).
//!
//! Covers:
//! - URL BLAKE3 pin verification and DAG/cycle/pin-conflict/unknown-manifest
//!   refusals in `library_resolution`
//! - Diff symmetry, `lock_or_pass` fallback, and `assess_effect` polarity in
//!   `lock_diff`
//! - Request/result tag injectivity, pure-platform omission, and permutation
//!   invariance in `roc_cap_req`

use std::collections::{BTreeSet, HashMap};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

#[derive(Default)]
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: Vec<String>) {
        self.deps.insert(manifest.hash.clone(), deps);
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self
            .deps
            .get(manifest_hash)
            .map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_manifest(
    name: &str,
    hash: &str,
    reqs: Vec<(&str, Option<u32>)>,
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .into_iter()
            .map(|(r, pin)| PlatformRequirement {
                name: r.to_owned(),
                version_pin: pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn make_facts(role_present: bool, tag_present: bool) -> AdmissionFacts {
    let mut roles = BTreeSet::new();
    if role_present {
        roles.insert("member".to_owned());
    }
    let mut tags = BTreeSet::new();
    if tag_present {
        tags.insert("verified".to_owned());
    }
    AdmissionFacts {
        agent: [1u8; 32],
        keys: BTreeSet::new(),
        roles,
        tags,
        members: BTreeSet::new(),
        scopes: None,
    }
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        Just(LockExpr::Role("member".to_owned())),
        Just(LockExpr::Tag("verified".to_owned())),
        Just(LockExpr::Not(Box::new(LockExpr::Tag("verified".to_owned())))),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("verified".to_owned()),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("verified".to_owned()),
        ])),
    ]
}

proptest! {
    #[test]
    fn url_bytes_pin_accepts_matching_digest_and_rejects_bitflips(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
    ) {
        let digest = blake3::hash(&payload).to_hex().to_string();
        let pin = format!("blake3:{digest}");
        let mut reg = MapRegistry::default();
        reg.insert(make_manifest("url-lib", &pin, vec![]), vec![]);

        let req = ImportRequest {
            importing_world: "world-a".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin.clone(),
            source: ImportSource::Url {
                url: "https://example.invalid/lib.tar".to_owned(),
            },
        };
        let surface = Some(CheckedSurface {
            platform: "platform-pure".to_owned(),
            catalog_version: "1".to_owned(),
        });

        let ok_rec = resolve_import_with_url_bytes(&reg, &req, surface.clone(), &payload);
        prop_assert!(ok_rec.is_ok());
        if let Ok(record) = ok_rec {
            prop_assert!(record.is_resolved());
            prop_assert!(!record.declared_only);
            prop_assert!(record.is_pure());
            prop_assert_eq!(record.closure_len(), 1);
        }

        // Flip one bit in the payload -> must fail closed with DigestMismatch.
        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        let bad_digest = resolve_import_with_url_bytes(&reg, &req, surface.clone(), &tampered);
        prop_assert_eq!(bad_digest, Err(UrlPinError::DigestMismatch));

        // Non-URL source -> must fail closed with NotUrlImport.
        let mut non_url = req.clone();
        non_url.source = ImportSource::Registry;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url, surface.clone(), &payload),
            Err(UrlPinError::NotUrlImport)
        );

        // Malformed pin (missing blake3: prefix) -> must fail closed with InvalidPin.
        let mut bad_pin = req;
        bad_pin.manifest_hash = digest;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin, surface, &payload),
            Err(UrlPinError::InvalidPin)
        );
    }

    #[test]
    fn library_resolution_handles_pin_agreement_conflict_cycle_and_missing(
        v1 in 1u32..10u32,
        v2 in 1u32..10u32,
    ) {
        let mut reg = MapRegistry::default();
        reg.insert(
            make_manifest("root", "h-root", vec![("time.now", Some(v1))]),
            vec!["h-dep".to_owned()],
        );
        reg.insert(
            make_manifest("dep", "h-dep", vec![("time.now", Some(v2))]),
            vec![],
        );

        let req = ImportRequest {
            importing_world: "world-b".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        if v1 == v2 {
            prop_assert!(rec.is_resolved());
            prop_assert_eq!(rec.closure_len(), 2);
            prop_assert!(rec.requires("time.now"));
            prop_assert_eq!(rec.pinned_version("time.now"), Some(v1));
            prop_assert!(!rec.is_pure());
        } else {
            prop_assert!(!rec.is_resolved());
            let mut expected = vec![v1, v2];
            expected.sort_unstable();
            prop_assert_eq!(
                rec.refusal(),
                Some(&ResolutionRefusal::PinConflict {
                    name: "time.now".to_owned(),
                    pins: expected,
                })
            );
        }

        // Cycle refusal must name a closed cycle starting and ending at the same manifest.
        let mut cyc = MapRegistry::default();
        cyc.insert(make_manifest("a", "h-a", vec![]), vec!["h-b".to_owned()]);
        cyc.insert(make_manifest("b", "h-b", vec![]), vec!["h-a".to_owned()]);
        let cyc_req = ImportRequest {
            importing_world: "world-c".to_owned(),
            library_name: "a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-a".to_owned(),
            source: ImportSource::Upload,
        };
        let cyc_rec = resolve_import(&cyc, &cyc_req, None);
        prop_assert!(!cyc_rec.is_resolved());
        if let ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) = &cyc_rec.outcome {
            prop_assert!(cycle.len() >= 3);
            prop_assert_eq!(cycle.first(), cycle.last());
        } else {
            prop_assert!(false, "expected Cycle refusal");
        }

        // Unknown manifest refusal.
        let missing_req = ImportRequest {
            importing_world: "world-d".to_owned(),
            library_name: "ghost".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-missing".to_owned(),
            source: ImportSource::Registry,
        };
        let missing_rec = resolve_import(&reg, &missing_req, None);
        prop_assert_eq!(
            missing_rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest {
                hash: "h-missing".to_owned(),
            })
        );
    }

    #[test]
    fn diff_locks_is_antisymmetric_and_reflexive(
        before_entries in prop::collection::vec((arb_verb(), arb_lock_expr()), 0..5),
        after_entries in prop::collection::vec((arb_verb(), arb_lock_expr()), 0..5),
    ) {
        let mut before = DomainLocks::new();
        for (v, e) in before_entries {
            before.insert(v, e);
        }
        let mut after = DomainLocks::new();
        for (v, e) in after_entries {
            after.insert(v, e);
        }

        // Reflexivity: diff against self is always empty.
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: n1, depth: d1, .. },
                    LockChange::Removed { nodes: n2, depth: d2, .. },
                )
                | (
                    LockChange::Removed { nodes: n1, depth: d1, .. },
                    LockChange::Added { nodes: n2, depth: d2, .. },
                ) => {
                    prop_assert_eq!(n1, n2);
                    prop_assert_eq!(d1, d2);
                }
                (
                    LockChange::Changed {
                        before_nodes: bn1,
                        after_nodes: an1,
                        before_depth: bd1,
                        after_depth: ad1,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: bn2,
                        after_nodes: an2,
                        before_depth: bd2,
                        after_depth: ad2,
                        ..
                    },
                ) => {
                    prop_assert_eq!(bn1, an2);
                    prop_assert_eq!(an1, bn2);
                    prop_assert_eq!(bd1, ad2);
                    prop_assert_eq!(ad1, bd2);
                }
                _ => prop_assert!(false, "asymmetric LockChange pair"),
            }
        }

        for v in Verb::ALL {
            if !before.contains_key(&v) {
                prop_assert_eq!(lock_or_pass(&before, v), LockExpr::Const(true));
            }
        }
    }

    #[test]
    fn assess_effect_reverses_polarity_when_swapped(
        verb in arb_verb(),
        e1 in arb_lock_expr(),
        e2 in arb_lock_expr(),
    ) {
        let mut before = DomainLocks::new();
        before.insert(verb, e1);
        let mut after = DomainLocks::new();
        after.insert(verb, e2);

        let probes = vec![
            make_facts(false, false),
            make_facts(true, false),
            make_facts(false, true),
            make_facts(true, true),
        ];

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        match (fwd, rev) {
            (LockEffect::Widens, LockEffect::Narrows)
            | (LockEffect::Narrows, LockEffect::Widens)
            | (LockEffect::Mixed, LockEffect::Mixed)
            | (LockEffect::Neutral, LockEffect::Neutral) => {}
            _ => prop_assert!(false, "unexpected polarity pair"),
        }
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
    }

    #[test]
    fn roc_cap_req_composition_is_order_independent_and_injective(
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
        reverse_order in any::<bool>(),
    ) {
        let mut caps: Vec<&str> = Vec::new();
        if include_time {
            caps.push("time.now");
        }
        if include_rand {
            caps.push("random.u64");
        }
        let mut rev_caps = caps.clone();
        if reverse_order {
            rev_caps.reverse();
        }

        let doc_a = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };
        let doc_b = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(rev_caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };

        if caps.is_empty() {
            prop_assert_eq!(compose_capability_declarations(&doc_a, PurityLevel::L1Pure).ok(), Some(None));
            prop_assert!(compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure).is_err());
            prop_assert_eq!(generate_cap_req(&doc_a, PurityLevel::L1Pure).ok(), Some(String::new()));
            prop_assert_eq!(generate_cap_result(&doc_a, PurityLevel::L1Pure).ok(), Some(String::new()));
        } else {
            let pair_a = compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure);
            let pair_b = compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure);
            prop_assert!(pair_a.is_ok());
            prop_assert!(pair_b.is_ok());
            if let (Ok(Some(a)), Ok(Some(b))) = (pair_a, pair_b) {
                prop_assert_eq!(&a, &b);
                if let Ok(tn) = CapName::parse("time.now") {
                    prop_assert_eq!(a.has_request_tag(tn), include_time);
                    prop_assert_eq!(a.has_result_tag(tn), include_time);
                }
                if let Ok(ru) = CapName::parse("random.u64") {
                    prop_assert_eq!(a.has_request_tag(ru), include_rand);
                    prop_assert_eq!(a.has_result_tag(ru), include_rand);
                }
                if let (Ok(tn), Ok(ru)) = (CapName::parse("time.now"), CapName::parse("random.u64")) {
                    prop_assert_ne!(request_tag_name(tn), request_tag_name(ru));
                    prop_assert_ne!(result_tag_name(tn), result_tag_name(ru));
                }
            }
        }
    }
}
