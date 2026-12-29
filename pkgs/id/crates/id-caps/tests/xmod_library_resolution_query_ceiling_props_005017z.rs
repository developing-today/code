//! Cross-module property-based tests for `library_resolution` and
//! `query_ceiling` (`id-caps`, Run 160 / `005017z`).
//!
//! Covers transitive requirement resolution, cycle naming, pin conflict
//! refusal, BLAKE3 URL-byte pin verification, freshness-ceiling capability
//! attenuation monotonicity, pre-engine refusal precedence, graph isolation,
//! and cross-module resolution-to-ceiling gating invariants.

use std::collections::{BTreeMap, HashMap};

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

struct MapRegistry {
    entries: HashMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    fn insert(&mut self, manifest: LibraryManifest, dependencies: Vec<String>) {
        let hash = manifest.hash.clone();
        self.entries.insert(hash, (manifest, dependencies));
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, dependencies)| RegistryEntry {
                manifest,
                dependencies: dependencies.as_slice(),
            })
    }
}

fn make_manifest(
    name: &str,
    hash: &str,
    requirements: Vec<PlatformRequirement>,
    source_url: Option<String>,
) -> LibraryManifest {
    let kind = if source_url.is_some() {
        LibraryKind::UrlLibrary
    } else {
        LibraryKind::SourceLibrary
    };
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url,
    }
}

fn make_request(hash: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: "world/demo".to_owned(),
        library_name: "root-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source,
    }
}

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn envelope_id(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn make_assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: envelope_id(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![graph_id]),
            Term::typed(2, vec![record_id]),
            Term::typed(3, vec![graph_id ^ record_id]),
        ),
        source_record: None,
    }
}

fn query_for(graph_id: u8) -> Result<Query, TestCaseError> {
    let var = Variable::new("s")
        .map_err(|err| TestCaseError::fail(format!("valid variable name failed: {err}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn feed_frontier(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

fn other_frontier(seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("other"), InputFrontier::relation(seq))])
}

const CATALOG_CAPS: [&str; 4] = ["records.read", "records.write", "RocCap", "time.now"];

proptest! {
    #[test]
    fn dag_transitive_union_sorted_and_purity_equivalence(
        root_mask in 0u8..16,
        mid_mask in 0u8..16,
        leaf_mask in 0u8..16,
        pin_flags in 0u8..16,
        pin_version in 1u32..8,
        direct_edge in any::<bool>(),
    ) {
        let build_reqs = |mask: u8, apply_pin: bool| -> Vec<PlatformRequirement> {
            let mut reqs = Vec::new();
            for (idx, cap_name) in CATALOG_CAPS.iter().enumerate() {
                if (mask & (1u8 << idx)) != 0 {
                    let version_pin = if apply_pin && (pin_flags & (1u8 << idx)) != 0 {
                        Some(pin_version)
                    } else {
                        None
                    };
                    reqs.push(PlatformRequirement {
                        name: (*cap_name).to_owned(),
                        version_pin,
                    });
                }
            }
            reqs
        };

        let mut reg = MapRegistry::new();
        let leaf_reqs = build_reqs(leaf_mask, true);
        let mid_reqs = build_reqs(mid_mask, false);
        let root_reqs = build_reqs(root_mask, true);

        reg.insert(make_manifest("leaf", "h-leaf", leaf_reqs, None), Vec::new());
        reg.insert(
            make_manifest("mid", "h-mid", mid_reqs, None),
            vec!["h-leaf".to_owned()],
        );
        let mut root_deps = vec!["h-mid".to_owned()];
        if direct_edge {
            root_deps.push("h-leaf".to_owned());
        }
        reg.insert(make_manifest("root-lib", "h-root", root_reqs, None), root_deps);

        let surface = CheckedSurface {
            platform: "pkgs/platform/default".to_owned(),
            catalog_version: "1".to_owned(),
        };
        let req = make_request("h-root", ImportSource::Registry);
        let record = resolve_import(&reg, &req, Some(surface.clone()));

        prop_assert!(record.is_resolved());
        prop_assert_eq!(record.refusal(), None);
        prop_assert!(!record.declared_only);
        prop_assert_eq!(record.checked_surface.clone(), Some(surface));
        prop_assert_eq!(record.closure_len(), 3);
        prop_assert_eq!(record.closure[0].hash.as_str(), "h-root");

        // Strictly sorted and deduplicated requirement names.
        for pair in record.transitive_requirements.windows(2) {
            prop_assert!(pair[0].name < pair[1].name);
        }

        let union_mask = root_mask | mid_mask | leaf_mask;
        prop_assert_eq!(record.is_pure(), union_mask == 0);

        let mut expected_pins: BTreeMap<&str, Option<u32>> = BTreeMap::new();
        for (idx, cap_name) in CATALOG_CAPS.iter().enumerate() {
            if (union_mask & (1u8 << idx)) != 0 {
                let pinned_in_root_or_leaf =
                    ((root_mask | leaf_mask) & (1u8 << idx)) != 0 && (pin_flags & (1u8 << idx)) != 0;
                expected_pins.insert(
                    *cap_name,
                    if pinned_in_root_or_leaf {
                        Some(pin_version)
                    } else {
                        None
                    },
                );
            }
        }

        prop_assert_eq!(record.transitive_requirements.len(), expected_pins.len());
        for (cap_name, expected_pin) in expected_pins {
            prop_assert!(record.requires(cap_name));
            prop_assert_eq!(record.pinned_version(cap_name), expected_pin);
        }
    }

    #[test]
    fn cycle_refusal_closes_loop_and_clears_requirements(
        cycle_len in 1usize..=3,
        cap_idx in 0usize..4,
    ) {
        let mut reg = MapRegistry::new();
        let reqs = vec![PlatformRequirement {
            name: CATALOG_CAPS[cap_idx].to_owned(),
            version_pin: Some(1),
        }];

        match cycle_len {
            1 => {
                reg.insert(
                    make_manifest("a", "h-a", reqs, None),
                    vec!["h-a".to_owned()],
                );
            }
            2 => {
                reg.insert(
                    make_manifest("a", "h-a", reqs.clone(), None),
                    vec!["h-b".to_owned()],
                );
                reg.insert(
                    make_manifest("b", "h-b", reqs, None),
                    vec!["h-a".to_owned()],
                );
            }
            _ => {
                reg.insert(
                    make_manifest("a", "h-a", reqs.clone(), None),
                    vec!["h-b".to_owned()],
                );
                reg.insert(
                    make_manifest("b", "h-b", reqs.clone(), None),
                    vec!["h-c".to_owned()],
                );
                reg.insert(
                    make_manifest("c", "h-c", reqs, None),
                    vec!["h-a".to_owned()],
                );
            }
        }

        let req = make_request("h-a", ImportSource::Upload);
        let record = resolve_import(&reg, &req, None);

        prop_assert!(!record.is_resolved());
        prop_assert!(!record.is_pure());
        prop_assert!(!record.declared_only);
        prop_assert!(record.transitive_requirements.is_empty());

        match &record.outcome {
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert_eq!(cycle.len(), cycle_len + 1);
                prop_assert_eq!(cycle.first(), cycle.last());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected cycle refusal, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn pin_conflict_reports_sorted_distinct_pins_and_unknown_manifest_names_missing_hash(
        pin_a in 1u32..100,
        delta in 1u32..100,
        swap_order in any::<bool>(),
        cap_idx in 0usize..4,
        missing_suffix in 0u32..10_000,
    ) {
        let pin_b = pin_a.saturating_add(delta);
        let (root_pin, dep_pin) = if swap_order {
            (pin_b, pin_a)
        } else {
            (pin_a, pin_b)
        };
        let cap_name = CATALOG_CAPS[cap_idx];

        let mut conflict_reg = MapRegistry::new();
        conflict_reg.insert(
            make_manifest(
                "dep",
                "h-dep",
                vec![PlatformRequirement {
                    name: cap_name.to_owned(),
                    version_pin: Some(dep_pin),
                }],
                None,
            ),
            Vec::new(),
        );
        conflict_reg.insert(
            make_manifest(
                "root-lib",
                "h-root",
                vec![PlatformRequirement {
                    name: cap_name.to_owned(),
                    version_pin: Some(root_pin),
                }],
                None,
            ),
            vec!["h-dep".to_owned()],
        );

        let record = resolve_import(&conflict_reg, &make_request("h-root", ImportSource::Registry), None);
        prop_assert!(!record.is_resolved());
        prop_assert!(record.transitive_requirements.is_empty());
        prop_assert_eq!(
            record.refusal(),
            Some(&ResolutionRefusal::PinConflict {
                name: cap_name.to_owned(),
                pins: vec![pin_a, pin_b],
            })
        );

        // Missing dependency hash refusal.
        let missing_hash = format!("h-missing-{missing_suffix}");
        let mut missing_reg = MapRegistry::new();
        missing_reg.insert(
            make_manifest("root-lib", "h-root", Vec::new(), None),
            vec![missing_hash.clone()],
        );
        let missing_rec = resolve_import(
            &missing_reg,
            &make_request("h-root", ImportSource::Registry),
            None,
        );
        prop_assert!(!missing_rec.is_resolved());
        prop_assert_eq!(
            missing_rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest { hash: missing_hash })
        );
    }

    #[test]
    fn url_bytes_blake3_pin_verification_and_declared_only_flag(
        payload in proptest::collection::vec(any::<u8>(), 0..128),
        extra_byte in any::<u8>(),
    ) {
        let hex = blake3::hash(&payload).to_hex().to_string();
        let valid_pin = format!("blake3:{hex}");
        let url_source = ImportSource::Url {
            url: "https://example.invalid/lib.kdl".to_owned(),
        };

        let mut reg = MapRegistry::new();
        reg.insert(
            make_manifest(
                "url-lib",
                &valid_pin,
                vec![PlatformRequirement {
                    name: "records.read".to_owned(),
                    version_pin: Some(1),
                }],
                Some("https://example.invalid/lib.kdl".to_owned()),
            ),
            Vec::new(),
        );

        let url_req = make_request(&valid_pin, url_source);

        // Without bytes, URL import is declared_only.
        let declared = resolve_import(&reg, &url_req, None);
        prop_assert!(declared.is_resolved());
        prop_assert!(declared.declared_only);

        // With matching bytes, declared_only clears to false.
        let verified = resolve_import_with_url_bytes(&reg, &url_req, None, &payload)
            .map_err(|err| TestCaseError::fail(format!("matching bytes rejected: {err:?}")))?;
        prop_assert!(verified.is_resolved());
        prop_assert!(!verified.declared_only);
        prop_assert_eq!(verified.transitive_requirements, declared.transitive_requirements);

        // Non-URL import is rejected with NotUrlImport.
        let reg_req = make_request(&valid_pin, ImportSource::Registry);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &reg_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        // Uppercase hex or missing prefix is rejected with InvalidPin.
        let upper_pin = format!("blake3:{}", hex.to_ascii_uppercase());
        if upper_pin != valid_pin {
            let upper_req = make_request(&upper_pin, url_req.source.clone());
            prop_assert_eq!(
                resolve_import_with_url_bytes(&reg, &upper_req, None, &payload),
                Err(UrlPinError::InvalidPin)
            );
        }
        let no_prefix_req = make_request(&hex, url_req.source.clone());
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &no_prefix_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        // Altered payload is rejected with DigestMismatch.
        let mut tampered = payload;
        tampered.push(extra_byte);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );
    }

    #[test]
    fn ceiling_query_cap_expiry_ttl_and_admits_lattice_laws(
        graph_id in any::<u8>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        ceiling_seq in 0u64..10_000,
        snap_seq in 0u64..10_000,
    ) {
        let query = query_for(graph_id)?;
        let cap = CeilingQueryCap::issue(
            graph(graph_id),
            &query,
            feed_frontier(ceiling_seq),
            expires_at,
        );

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.remaining_ttl_secs(now) == 0, cap.is_expired(now));
        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.admits(&feed_frontier(snap_seq)), snap_seq <= ceiling_seq);
        prop_assert!(!cap.admits(&other_frontier(snap_seq)));
    }

    #[test]
    fn ceiling_query_cap_attenuation_monotonicity_and_refusals(
        graph_id in any::<u8>(),
        orig_exp in 0u64..100_000,
        new_exp in 0u64..100_000,
        orig_seq in 0u64..10_000,
        new_seq in 0u64..10_000,
        probe_seq in 0u64..10_000,
        probe_now in 0u64..100_000,
    ) {
        let query = query_for(graph_id)?;
        let orig = CeilingQueryCap::issue(
            graph(graph_id),
            &query,
            feed_frontier(orig_seq),
            orig_exp,
        );

        let res = orig.attenuate(new_exp, feed_frontier(new_seq));
        if new_exp > orig_exp {
            prop_assert_eq!(
                res.clone(),
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: orig_exp,
                    requested: new_exp,
                })
            );
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "cap_later_expiry");
            }
        } else if new_seq > orig_seq {
            prop_assert_eq!(res.clone(), Err(CeilingAttenuateError::RaisedCeiling));
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "cap_raised_ceiling");
            }
        } else {
            let narrowed = res.map_err(|err| {
                TestCaseError::fail(format!("valid attenuation failed: {err}"))
            })?;
            prop_assert_eq!(narrowed.graph, orig.graph);
            prop_assert_eq!(narrowed.query_digest, orig.query_digest);
            prop_assert_eq!(narrowed.expires_at, new_exp);

            let probe = feed_frontier(probe_seq);
            if narrowed.admits(&probe) {
                prop_assert!(orig.admits(&probe));
            }
            if orig.is_expired(probe_now) {
                prop_assert!(narrowed.is_expired(probe_now));
            }
        }

        // Incomparable ceiling is always refused when expiry does not widen.
        let incomp = orig.attenuate(orig_exp, other_frontier(new_seq));
        prop_assert_eq!(incomp.clone(), Err(CeilingAttenuateError::IncomparableCeiling));
        if let Err(err) = incomp {
            prop_assert_eq!(err.code(), "cap_incomparable_ceiling");
        }
    }

    #[test]
    fn serve_within_ceiling_refusal_precedence_and_error_classification(
        graph_a in 0u8..250,
        ceiling_seq in 0u64..5_000,
        above_delta in 1u64..500,
        expires_at in 10u64..50_000,
    ) {
        let graph_b = graph_a.wrapping_add(1);
        let q_a = query_for(graph_a)?;
        let q_b = query_for(graph_b)?;
        let snap = Snapshot::new(vec![make_assertion(graph_a, 1), make_assertion(graph_b, 2)]);
        let cap = CeilingQueryCap::issue(
            graph(graph_a),
            &q_a,
            feed_frontier(ceiling_seq),
            expires_at,
        );

        let above = feed_frontier(ceiling_seq.saturating_add(above_delta));
        let incomp = other_frontier(1);
        let active_now = expires_at - 1;

        // 1. Expired beats wrong query and above-ceiling frontier.
        let err_exp = serve_within_ceiling(&cap, &q_b, &snap, &above, &Profile::INITIAL, expires_at);
        prop_assert_eq!(err_exp.clone(), Err(CeilingServeError::Expired));
        if let Err(err) = err_exp {
            prop_assert_eq!(err.class(), "cap_expired");
            prop_assert!(err.is_cap_refusal());
            prop_assert!(!err.is_frontier_refusal());
        }

        // 2. DigestMismatch beats above-ceiling and incomparable frontier when not expired.
        let err_digest = serve_within_ceiling(&cap, &q_b, &snap, &incomp, &Profile::INITIAL, active_now);
        prop_assert_eq!(err_digest.clone(), Err(CeilingServeError::DigestMismatch));
        if let Err(err) = err_digest {
            prop_assert_eq!(err.class(), "cap_digest_mismatch");
            prop_assert!(err.is_cap_refusal());
            prop_assert!(!err.is_frontier_refusal());
        }

        // 3. AboveCeiling when non-expired and query matches.
        let err_above = serve_within_ceiling(&cap, &q_a, &snap, &above, &Profile::INITIAL, active_now);
        prop_assert_eq!(err_above.clone(), Err(CeilingServeError::AboveCeiling));
        if let Err(err) = err_above {
            prop_assert_eq!(err.class(), "cap_above_freshness_ceiling");
            prop_assert!(err.is_cap_refusal());
            prop_assert!(err.is_frontier_refusal());
        }

        // 4. IncomparableFrontier when non-expired and query matches.
        let err_incomp = serve_within_ceiling(&cap, &q_a, &snap, &incomp, &Profile::INITIAL, active_now);
        prop_assert_eq!(err_incomp.clone(), Err(CeilingServeError::IncomparableFrontier));
        if let Err(err) = err_incomp {
            prop_assert_eq!(err.class(), "cap_frontier_incomparable");
            prop_assert!(err.is_cap_refusal());
            prop_assert!(err.is_frontier_refusal());
        }
    }

    #[test]
    fn serve_within_ceiling_graph_isolation_and_valid_serve(
        graph_a in 0u8..250,
        snap_seq in 0u64..5_000,
        headroom in 0u64..500,
        now in 0u64..50_000,
        ttl in 1u64..10_000,
    ) {
        let graph_b = graph_a.wrapping_add(1);
        let q_a = query_for(graph_a)?;
        let q_b = query_for(graph_b)?;
        let snap = Snapshot::new(vec![make_assertion(graph_a, 1), make_assertion(graph_b, 2)]);
        let ceiling_seq = snap_seq.saturating_add(headroom);
        let expires_at = now.saturating_add(ttl);

        // Authorized graph read serves exactly 1 row from graph_a.
        let cap_a = CeilingQueryCap::issue(
            graph(graph_a),
            &q_a,
            feed_frontier(ceiling_seq),
            expires_at,
        );
        let page = serve_within_ceiling(
            &cap_a,
            &q_a,
            &snap,
            &feed_frontier(snap_seq),
            &Profile::INITIAL,
            now,
        )
        .map_err(|err| TestCaseError::fail(format!("valid ceiling serve failed: {err}")))?;
        prop_assert_eq!(page.rows.len(), 1);
        prop_assert!(page.complete);

        // Cap authorized for graph_a but pinned to a query naming graph_b is refused by the engine.
        let cross_graph_cap = CeilingQueryCap::issue(
            graph(graph_a),
            &q_b,
            feed_frontier(ceiling_seq),
            expires_at,
        );
        let engine_err = serve_within_ceiling(
            &cross_graph_cap,
            &q_b,
            &snap,
            &feed_frontier(snap_seq),
            &Profile::INITIAL,
            now,
        );
        match engine_err {
            Err(err @ CeilingServeError::Query(inner)) => {
                prop_assert!(!err.is_cap_refusal());
                prop_assert!(!err.is_frontier_refusal());
                prop_assert_eq!(err.class(), inner.class());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected engine query refusal for cross-graph query, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn xmod_resolved_library_surface_gating_ceiling_query_cap(
        graph_id in 0u8..250,
        ceiling_seq in 5u64..1_000,
        narrow_seq in 0u64..=5,
        snap_seq in 0u64..20,
        verify_url_bytes in any::<bool>(),
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let hex = blake3::hash(&payload).to_hex().to_string();
        let pin = format!("blake3:{hex}");
        let url = "https://example.invalid/query-helper.kdl".to_owned();

        let mut reg = MapRegistry::new();
        reg.insert(
            make_manifest(
                "query-helper",
                &pin,
                vec![PlatformRequirement {
                    name: "records.read".to_owned(),
                    version_pin: Some(1),
                }],
                Some(url.clone()),
            ),
            Vec::new(),
        );
        let req = make_request(&pin, ImportSource::Url { url });
        let record = if verify_url_bytes {
            resolve_import_with_url_bytes(&reg, &req, None, &payload)
                .map_err(|err| TestCaseError::fail(format!("verified URL bytes failed: {err:?}")))?
        } else {
            resolve_import(&reg, &req, None)
        };

        let query = query_for(graph_id)?;
        let snap = Snapshot::new(vec![make_assertion(graph_id, 1)]);
        let root_cap = CeilingQueryCap::issue(
            graph(graph_id),
            &query,
            feed_frontier(ceiling_seq),
            1_000,
        );
        let narrowed = root_cap
            .attenuate(500, feed_frontier(narrow_seq))
            .map_err(|err| TestCaseError::fail(format!("narrowing failed: {err}")))?;

        let library_gate_ok =
            record.is_resolved() && !record.declared_only && record.requires("records.read");
        prop_assert_eq!(library_gate_ok, verify_url_bytes);

        let serve_res = serve_within_ceiling(
            &narrowed,
            &query,
            &snap,
            &feed_frontier(snap_seq),
            &Profile::INITIAL,
            250,
        );
        prop_assert_eq!(serve_res.is_ok(), snap_seq <= narrow_seq);
        if library_gate_ok && snap_seq <= narrow_seq {
            prop_assert!(serve_res.is_ok());
            prop_assert!(root_cap.admits(&feed_frontier(snap_seq)));
        }
    }
}
