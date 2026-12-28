//! Cross-module property-based tests for `library_resolution` and `query_cap_terms`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T16:41:24Z
//! - Run timestamp (America/Chicago): 2026-12-27T10:41:24-06:00
//! - Randomization seed: Gemini|2026-12-27T16:41:24Z|2026-12-27T10:41:24-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, resolve_import,
};
use id_caps::query_cap::QueryCap;
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadMode, TermsAttenuateError, freshness_narrows,
};
use id_core::graph::query::{
    Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::FreshnessContract;
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

#[derive(Default)]
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn add(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            deps.iter().map(|s| (*s).to_owned()).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|(n, pin)| PlatformRequirement {
                name: (*n).to_owned(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn make_snapshot_and_query(graph_byte: u8) -> (Snapshot, Query) {
    let g = LogicalGraphId::new([graph_byte; 32]);
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [graph_byte; 32],
        )),
        index: 0,
        graph: g,
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    let s = Variable::new("s").unwrap();
    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    };
    (Snapshot::new(vec![assertion]), q)
}

proptest! {
    #[test]
    fn library_resolution_diamond_closure_deduplicates_and_merges_pins(
        pin_ver in 1u32..=9u32,
        include_dep_cap in any::<bool>(),
    ) {
        let mut reg = MapRegistry::default();
        reg.add(make_manifest("root", "h-root", &[("RocCap", None)]), &["h-left", "h-right"]);
        let left_caps: &[(&str, Option<u32>)] =
            if include_dep_cap { &[("records.read", Some(pin_ver))] } else { &[] };
        reg.add(make_manifest("left", "h-left", left_caps), &["h-base"]);
        reg.add(make_manifest("right", "h-right", &[]), &["h-base"]);
        reg.add(make_manifest("base", "h-base", &[("time.now", None)]), &[]);

        let req = ImportRequest {
            importing_world: "world:test".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(rec.is_resolved());
        prop_assert_eq!(rec.closure_len(), 4);
        prop_assert!(!rec.is_pure());
        prop_assert!(rec.requires("RocCap"));
        prop_assert!(rec.requires("time.now"));
        prop_assert_eq!(rec.requires("records.read"), include_dep_cap);
        if include_dep_cap {
            prop_assert_eq!(rec.pinned_version("records.read"), Some(pin_ver));
        }

        // Missing root manifest refuses cleanly.
        let missing = ImportRequest {
            manifest_hash: "h-missing".to_owned(),
            ..req
        };
        let refused = resolve_import(&reg, &missing, None);
        prop_assert!(!refused.is_resolved());
        prop_assert!(refused.refusal().is_some());
    }

    #[test]
    fn query_cap_terms_read_mode_freshness_and_attenuation_monotonicity(
        graph_byte in 1u8..=200u8,
        expires_at in 500u64..=10_000u64,
        narrow_delta in 1u64..=100u64,
    ) {
        prop_assert!(ReadMode::Live.covers(ReadMode::Live));
        prop_assert!(ReadMode::Live.covers(ReadMode::OneShot));
        prop_assert!(ReadMode::OneShot.covers(ReadMode::OneShot));
        prop_assert!(!ReadMode::OneShot.covers(ReadMode::Live));
        prop_assert!(freshness_narrows(
            FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
            FreshnessContract::ServeAndName,
        ), "RequireFreshProof must narrow ServeAndName");
        prop_assert!(!freshness_narrows(
            FreshnessContract::ServeAndName,
            FreshnessContract::RequireFreshProof { max_age_ms: 1_000 },
        ), "ServeAndName must not narrow RequireFreshProof");

        let (snapshot, q) = make_snapshot_and_query(graph_byte);
        let cap = QueryCap::issue_for_snapshot(
            LogicalGraphId::new([graph_byte; 32]),
            &q,
            &snapshot,
            expires_at,
        );
        let live_terms = QueryCapTerms::new(
            cap,
            "notes",
            FreshnessContract::ServeAndName,
            ReadMode::Live,
        );

        let narrowed = live_terms
            .attenuate(Narrowing {
                expires_at: Some(expires_at - narrow_delta),
                freshness: Some(FreshnessContract::RequireFreshProof { max_age_ms: 1_000 }),
                mode: Some(ReadMode::OneShot),
            })
            .unwrap();

        // Attempting to widen mode or freshness back from OneShot/Confirmed must fail closed.
        prop_assert!(matches!(
            narrowed.attenuate(Narrowing {
                mode: Some(ReadMode::Live),
                ..Narrowing::default()
            }),
            Err(TermsAttenuateError::WiderMode { .. })
        ), "expected Err(TermsAttenuateError::WiderMode)");
        prop_assert!(matches!(
            narrowed.attenuate(Narrowing {
                freshness: Some(FreshnessContract::ServeAndName),
                ..Narrowing::default()
            }),
            Err(TermsAttenuateError::LooserFreshness { .. })
        ), "expected Err(TermsAttenuateError::LooserFreshness)");
    }
}
