//! Cross-module property tests for `library_resolution` x `query_ceiling`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T16:46:56Z,
//! chicago=2026-12-25T10:46:56-06:00,
//! seed=Gemini|2026-12-25T16:46:56Z|2026-12-25T10:46:56-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

#[derive(Default)]
struct MemRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MemRegistry {
    fn add(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            deps.iter().map(|s| (*s).to_owned()).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MemRegistry {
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
            .map(|(n, p)| PlatformRequirement {
                name: (*n).to_owned(),
                version_pin: *p,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn frontier_at(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

fn make_query(graph_byte: u8) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn make_snapshot(graph_byte: u8) -> Snapshot {
    let rec = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1; 32]));
    let triple = Triple::new(
        Term::typed(1, vec![10]),
        Term::typed(2, vec![20]),
        Term::typed(3, vec![30]),
    );
    Snapshot::new(vec![StoredAssertion {
        record: rec,
        index: 0,
        graph: LogicalGraphId::new([graph_byte; 32]),
        triple,
        source_record: None,
    }])
}

proptest! {
    #[test]
    fn prop_library_resolution_merges_pins_and_detects_conflicts_and_cycles(
        pin_a in prop::option::of(1u32..5),
        pin_b in prop::option::of(1u32..5),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let digest = format!("blake3:{}", blake3::hash(&payload).to_hex());
        let mut reg = MemRegistry::default();
        reg.add(make_manifest("leaf", "h-leaf", &[("kv.get", pin_b)]), &[]);
        reg.add(make_manifest("root", &digest, &[("kv.get", pin_a), ("time.now", None)]), &["h-leaf"]);

        let req = ImportRequest {
            importing_world: "world-1".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: digest.clone(),
            source: ImportSource::Url {
                url: "https://example.com/root.roc".to_owned(),
            },
        };
        let surface = Some(CheckedSurface {
            platform: "web_wasm".to_owned(),
            catalog_version: "1".to_owned(),
        });

        // Unverified URL import is declared_only=true; verified bytes clear declared_only.
        let unverified = resolve_import(&reg, &req, surface.clone());
        prop_assert!(unverified.declared_only);

        let verified = resolve_import_with_url_bytes(&reg, &req, surface.clone(), &payload).unwrap();
        prop_assert!(!verified.declared_only);

        // Tampered bytes fail with DigestMismatch.
        let mut tampered = payload;
        tampered[0] ^= 0xff;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &req, surface, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        match (pin_a, pin_b) {
            (Some(a), Some(b)) if a != b => {
                prop_assert!(!verified.is_resolved());
                let mut expected = vec![a, b];
                expected.sort_unstable();
                prop_assert_eq!(
                    verified.refusal(),
                    Some(&ResolutionRefusal::PinConflict {
                        name: "kv.get".to_owned(),
                        pins: expected,
                    })
                );
            }
            _ => {
                prop_assert!(verified.is_resolved());
                prop_assert_eq!(verified.closure_len(), 2);
                prop_assert!(!verified.is_pure());
                prop_assert!(verified.requires("kv.get"));
                prop_assert!(verified.requires("time.now"));
                prop_assert_eq!(verified.pinned_version("kv.get"), pin_a.or(pin_b));
            }
        }

        // Cycle detection refuses with ResolutionRefusal::Cycle.
        let mut cyc = MemRegistry::default();
        cyc.add(make_manifest("a", "ha", &[]), &["hb"]);
        cyc.add(make_manifest("b", "hb", &[]), &["ha"]);
        let cyc_req = ImportRequest {
            importing_world: "world-1".to_owned(),
            library_name: "a".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "ha".to_owned(),
            source: ImportSource::Registry,
        };
        let cyc_rec = resolve_import(&cyc, &cyc_req, None);
        prop_assert!(matches!(
            cyc_rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
        ), "expected Cycle refusal");
    }

    #[test]
    fn prop_ceiling_query_cap_attenuation_and_serve_boundary(
        graph_byte in 1u8..200,
        ceiling_seq in 5u64..100,
        snap_seq in 0u64..150,
        expires_at in 500u64..5_000,
        now in 0u64..6_000,
        att_seq in 0u64..150,
        att_exp in 0u64..6_000,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let query = make_query(graph_byte);
        let other_query = make_query(graph_byte.wrapping_add(1));
        let snap = make_snapshot(graph_byte);
        let cap = CeilingQueryCap::issue(graph, &query, frontier_at("feed", ceiling_seq), expires_at);

        prop_assert!(cap.matches_query(&query));
        prop_assert!(!cap.matches_query(&other_query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));

        // Attenuation narrows expiry and ceiling, never widens.
        let att_res = cap.attenuate(att_exp, frontier_at("feed", att_seq));
        if att_exp > expires_at {
            prop_assert_eq!(
                att_res,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: att_exp,
                })
            );
        } else if att_seq > ceiling_seq {
            prop_assert_eq!(att_res, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            let narrowed = att_res.unwrap();
            prop_assert_eq!(narrowed.graph, cap.graph);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            prop_assert_eq!(narrowed.expires_at, att_exp);
        }

        // Incomparable ceiling is refused.
        prop_assert_eq!(
            cap.attenuate(expires_at, frontier_at("other_input", 1)),
            Err(CeilingAttenuateError::IncomparableCeiling)
        );

        // Serve boundary ordering: Expired -> DigestMismatch -> AboveCeiling -> Ok.
        let snap_frontier = frontier_at("feed", snap_seq);
        prop_assert_eq!(cap.admits(&snap_frontier), snap_seq <= ceiling_seq);
        let profile = Profile::INITIAL;
        let served = serve_within_ceiling(&cap, &query, &snap, &snap_frontier, &profile, now);
        if now >= expires_at {
            prop_assert_eq!(served, Err(CeilingServeError::Expired));
        } else if snap_seq > ceiling_seq {
            prop_assert_eq!(served.clone(), Err(CeilingServeError::AboveCeiling));
            if let Err(err) = served {
                prop_assert!(err.is_cap_refusal());
                prop_assert!(err.is_frontier_refusal());
            }
        } else {
            prop_assert!(served.is_ok());
        }

        // Wrong query digest is refused before engine when not expired.
        if now < expires_at {
            prop_assert_eq!(
                serve_within_ceiling(&cap, &other_query, &snap, &snap_frontier, &profile, now),
                Err(CeilingServeError::DigestMismatch)
            );
            prop_assert_eq!(
                serve_within_ceiling(
                    &cap,
                    &query,
                    &snap,
                    &frontier_at("other_input", 1),
                    &profile,
                    now,
                ),
                Err(CeilingServeError::IncomparableFrontier)
            );
        }
    }
}
