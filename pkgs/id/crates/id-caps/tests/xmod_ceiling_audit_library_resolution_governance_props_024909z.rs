//! Cross-module property-based tests for `ceiling_audit`,
//! `library_resolution`, and `governance` invariants in `id-caps`.
//!
//! Run 92 (`024909z`) additive producer audit batch.
//! Refs #20785, Refs #4403.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::governance::GovernanceScopes;
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionRefusal, UrlPinError, resolve_import, resolve_import_with_url_bytes,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

const WIRE_SCOPE_PAIRS: [(&str, GovernanceScopes); 9] = [
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    fn insert(&mut self, hash: String, manifest: LibraryManifest, deps: Vec<String>) {
        self.entries.insert(hash, (manifest, deps));
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, deps)| RegistryEntry {
                manifest,
                dependencies: deps.as_slice(),
            })
    }
}

fn parse_manifest(
    name: &str,
    version: &str,
    reqs: &[(&str, Option<u32>)],
) -> Result<LibraryManifest, String> {
    // Build the manifest value directly. The text parser now fail-closes on
    // any pin that differs from the production catalog version (#5956 §1),
    // so text manifests can no longer express the arbitrary pin combinations
    // these resolution properties exercise; pin consistency is a resolution
    // concern, and resolve_import still refuses inconsistent pins. The value
    // built here is exactly what the previous text produced: a source-library
    // / compile-in manifest with the same name, version, hash and license.
    Ok(LibraryManifest {
        name: name.to_owned(),
        version: version.to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: "blake3:9f2a".to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|(name, pin)| PlatformRequirement {
                name: (*name).to_owned(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    })
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    (0_usize..ALL_PURITY_LEVELS.len()).prop_map(|idx| ALL_PURITY_LEVELS[idx])
}

fn arb_recognized_scopes() -> impl Strategy<Value = GovernanceScopes> {
    let all = GovernanceScopes::all_recognized().bits();
    (0_u16..=all).prop_filter_map("recognized bits", GovernanceScopes::from_bits)
}

proptest! {
    /// Property 1: `audit_default_registry_with_purity_ceiling` preserves the
    /// default entry set, classifies every purity finding consistently, and
    /// is monotonically non-increasing in baseline-break findings as ceiling rises.
    #[test]
    fn prop_ceiling_audit_default_registry_entry_and_finding_coherence(
        idx_lo in 0_usize..ALL_PURITY_LEVELS.len(),
        idx_hi in 0_usize..ALL_PURITY_LEVELS.len(),
    ) {
        let (lo, hi) = if idx_lo <= idx_hi {
            (ALL_PURITY_LEVELS[idx_lo], ALL_PURITY_LEVELS[idx_hi])
        } else {
            (ALL_PURITY_LEVELS[idx_hi], ALL_PURITY_LEVELS[idx_lo])
        };

        let base = audit_default_registry();
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        prop_assert_eq!(&audit_lo.entries, &base.entries);
        prop_assert_eq!(&audit_hi.entries, &base.entries);
        prop_assert_eq!(
            audit_lo.purity_findings().count(),
            audit_lo.findings.iter().filter(|f| f.is_purity_finding()).count()
        );

        let breaks_lo = audit_lo
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_lo >= breaks_hi);
    }

    /// Property 2: `audit_declared_purity` fails closed on wildcards and
    /// unknown names, and accepts certified registry entries at their own
    /// minimum purity level.
    #[test]
    fn prop_ceiling_audit_declared_purity_fails_closed_on_unknown_and_under_declaration(
        declared in arb_purity_level(),
        unknown_idx in 0_usize..3_usize,
        entry_seed in 0_usize..100_usize,
    ) {
        let bad_names = ["*", "<unknown>", "RegistryProbe"];
        let bad_name = bad_names[unknown_idx];
        let bad_findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(bad_name, declared)]);
        prop_assert_eq!(
            bad_findings,
            vec![CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name: bad_name,
                declared,
                derived: PurityLevel::UnscopedImpure,
            }]
        );

        let base = audit_default_registry();
        if !base.entries.is_empty() {
            let entry = base.entries[entry_seed % base.entries.len()];
            let check = audit_declared_purity(&PROVIDER_REGISTRY, &[(entry.name, entry.min_purity_level)]);
            if entry.min_purity_level.is_certified() {
                prop_assert!(check.is_empty());
            } else {
                prop_assert_eq!(check.len(), 1);
            }
        }
    }

    /// Property 3: Linear dependency chains resolve with exact closure length,
    /// `declared_only == false` for registry/upload imports, and merged
    /// transitive requirements.
    #[test]
    fn prop_library_resolution_linear_chain_closure_and_transitive_requirements(
        chain_len in 1_usize..=5_usize,
        pin_ver in 1_u32..=4_u32,
        is_upload in any::<bool>(),
    ) {
        let mut reg = MapRegistry::new();
        for idx in 0..chain_len {
            let hash = format!("blake3:node-{idx}");
            let name = format!("lib-{idx}");
            let reqs: Vec<(&str, Option<u32>)> = if idx + 1 == chain_len {
                vec![("time.now", Some(pin_ver))]
            } else {
                vec![]
            };
            let Ok(manifest) = parse_manifest(&name, "1.0.0", &reqs) else {
                prop_assert!(false, "manifest parse failed");
                return Ok(());
            };
            let deps = if idx + 1 < chain_len {
                vec![format!("blake3:node-{}", idx + 1)]
            } else {
                vec![]
            };
            reg.insert(hash, manifest, deps);
        }

        let req = ImportRequest {
            importing_world: "world-a".to_owned(),
            library_name: "lib-0".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "blake3:node-0".to_owned(),
            source: if is_upload {
                ImportSource::Upload
            } else {
                ImportSource::Registry
            },
        };
        let record = resolve_import(
            &reg,
            &req,
            Some(CheckedSurface {
                platform: "roc-world".to_owned(),
                catalog_version: "1".to_owned(),
            }),
        );
        prop_assert!(record.is_resolved());
        prop_assert!(!record.declared_only);
        prop_assert_eq!(record.closure_len(), chain_len);
        prop_assert!(!record.is_pure());
        prop_assert!(record.requires("time.now"));
        prop_assert_eq!(record.pinned_version("time.now"), Some(pin_ver));
    }

    /// Property 4: Cycles and unknown manifest hashes in the dependency graph
    /// fail closed with exact `Cycle` and `UnknownManifest` refusals.
    #[test]
    fn prop_library_resolution_cycle_and_unknown_manifest_fail_closed(
        cycle_len in 1_usize..=4_usize,
        missing_id in 0_u16..=500_u16,
    ) {
        let mut cycle_reg = MapRegistry::new();
        for idx in 0..cycle_len {
            let hash = format!("blake3:cyc-{idx}");
            let next_hash = format!("blake3:cyc-{}", (idx + 1) % cycle_len);
            let Ok(manifest) = parse_manifest(&format!("c-{idx}"), "1.0.0", &[]) else {
                prop_assert!(false, "cycle manifest parse failed");
                return Ok(());
            };
            cycle_reg.insert(hash, manifest, vec![next_hash]);
        }
        let cyc_req = ImportRequest {
            importing_world: "world-c".to_owned(),
            library_name: "c-0".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "blake3:cyc-0".to_owned(),
            source: ImportSource::Registry,
        };
        let cyc_rec = resolve_import(&cycle_reg, &cyc_req, None);
        prop_assert!(!cyc_rec.is_resolved());
        match cyc_rec.refusal() {
            Some(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert_eq!(cycle.len(), cycle_len + 1);
                prop_assert_eq!(cycle.first(), cycle.last());
            }
            other => prop_assert!(false, "expected Cycle refusal, got {other:?}"),
        }

        let empty_reg = MapRegistry::new();
        let missing_hash = format!("blake3:missing-{missing_id}");
        let miss_req = ImportRequest {
            importing_world: "world-m".to_owned(),
            library_name: "missing".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: missing_hash.clone(),
            source: ImportSource::Registry,
        };
        let miss_rec = resolve_import(&empty_reg, &miss_req, None);
        prop_assert_eq!(
            miss_rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest { hash: missing_hash })
        );
    }

    /// Property 5: Conflicting catalog version pins across a closure refuse
    /// with ascending `PinConflict`, whereas matching pins resolve cleanly.
    #[test]
    fn prop_library_resolution_pin_conflict_refuses_inconsistent_versions(
        pin_a in 1_u32..=10_u32,
        pin_b in 1_u32..=10_u32,
    ) {
        let mut reg = MapRegistry::new();
        let Ok(root_m) = parse_manifest("root", "1.0.0", &[("time.now", Some(pin_a))]) else {
            prop_assert!(false, "root manifest parse failed");
            return Ok(());
        };
        let Ok(dep_m) = parse_manifest("dep", "1.0.0", &[("time.now", Some(pin_b))]) else {
            prop_assert!(false, "dep manifest parse failed");
            return Ok(());
        };
        reg.insert("blake3:root".to_owned(), root_m, vec!["blake3:dep".to_owned()]);
        reg.insert("blake3:dep".to_owned(), dep_m, vec![]);

        let req = ImportRequest {
            importing_world: "world-p".to_owned(),
            library_name: "root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "blake3:root".to_owned(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        if pin_a == pin_b {
            prop_assert!(rec.is_resolved());
            prop_assert_eq!(rec.pinned_version("time.now"), Some(pin_a));
        } else {
            let expected_pins = if pin_a < pin_b {
                vec![pin_a, pin_b]
            } else {
                vec![pin_b, pin_a]
            };
            prop_assert_eq!(
                rec.refusal(),
                Some(&ResolutionRefusal::PinConflict {
                    name: "time.now".to_owned(),
                    pins: expected_pins,
                })
            );
        }
    }

    /// Property 6: `resolve_import_with_url_bytes` enforces `NotUrlImport`,
    /// `InvalidPin`, and `DigestMismatch`, resolving with `declared_only == false`
    /// only when the exact BLAKE3 digest matches.
    #[test]
    fn prop_library_resolution_url_bytes_pin_verification_invariants(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        flip_byte in 1_u8..=255_u8,
    ) {
        let digest = blake3::hash(&payload).to_hex().as_str().to_owned();
        let pin_hash = format!("blake3:{digest}");
        let mut reg = MapRegistry::new();
        let Ok(manifest) = parse_manifest("url-lib", "1.0.0", &[]) else {
            prop_assert!(false, "url-lib manifest parse failed");
            return Ok(());
        };
        reg.insert(pin_hash.clone(), manifest, vec![]);

        let url_req = ImportRequest {
            importing_world: "world-u".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin_hash.clone(),
            source: ImportSource::Url {
                url: "https://example.invalid/lib.roc".to_owned(),
            },
        };
        match resolve_import_with_url_bytes(&reg, &url_req, None, &payload) {
            Ok(rec) => {
                prop_assert!(rec.is_resolved());
                prop_assert!(!rec.declared_only);
                prop_assert!(rec.is_pure());
            }
            Err(err) => prop_assert!(false, "expected valid URL pin resolution, got {err:?}"),
        }

        let mut mutated = payload.clone();
        mutated[0] ^= flip_byte;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &mutated),
            Err(UrlPinError::DigestMismatch)
        );

        let mut bad_pin_req = url_req.clone();
        bad_pin_req.manifest_hash = "sha256:not-blake3".to_owned();
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_pin_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        let mut non_url_req = url_req;
        non_url_req.source = ImportSource::Registry;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );
    }

    /// Property 7: `GovernanceScopes` bitset round-trips through `from_bits`,
    /// rejects any unrecognized high bits, and forms a commutative lattice
    /// with identity `implied()`.
    #[test]
    fn prop_governance_scopes_bits_lattice_and_unknown_bit_rejection(
        raw in any::<u16>(),
        a in arb_recognized_scopes(),
        b in arb_recognized_scopes(),
        c in arb_recognized_scopes(),
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw);
        if raw & !all_bits == 0 {
            prop_assert_eq!(parsed.map(GovernanceScopes::bits), Some(raw));
        } else {
            prop_assert_eq!(parsed, None);
        }

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert!(a.contains(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.implied(), a);
    }

    /// Property 8: `GovernanceScopes::attenuate` succeeds iff the parent holds
    /// `DELEGATE` and contains every requested bit; it can never manufacture
    /// `SUCCEED` or any unheld scope.
    #[test]
    fn prop_governance_scopes_attenuation_requires_delegate_and_subset(
        parent in arb_recognized_scopes(),
        requested in arb_recognized_scopes(),
    ) {
        let result = parent.attenuate(requested);
        let allowed = parent.contains(GovernanceScopes::DELEGATE) && parent.contains(requested);
        if allowed {
            prop_assert_eq!(result, Some(requested));
            if !parent.is_successor() {
                prop_assert!(!requested.is_successor());
            }
        } else {
            prop_assert_eq!(result, None);
        }
    }

    /// Property 9: `GovernanceScopes::from_names` computes the exact bitwise
    /// union of all 9 wire names, rejects unknown names, and every built-in
    /// role preset covers `MODERATION` without granting `SUCCEED`.
    #[test]
    fn prop_governance_scopes_from_names_and_role_presets_never_grant_succeed(
        mask in 0_u16..512_u16,
        unknown_id in 0_u16..=500_u16,
    ) {
        let mut names = Vec::new();
        let mut expected = GovernanceScopes::EMPTY;
        for (bit, &(name, scope)) in WIRE_SCOPE_PAIRS.iter().enumerate() {
            if (mask & (1_u16 << bit)) != 0 {
                names.push(name);
                expected = expected.union(scope);
            }
        }
        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        let bogus = format!("unknown_scope_{unknown_id}");
        let mut bad_names = names;
        bad_names.push(bogus.as_str());
        prop_assert_eq!(GovernanceScopes::from_names(bad_names), None);

        for &role in GovernanceScopes::ROLES {
            match GovernanceScopes::from_role(role) {
                Some(role_scopes) => {
                    prop_assert!(role_scopes.is_moderator());
                    prop_assert!(!role_scopes.is_successor());
                }
                None => prop_assert!(false, "built-in role {role} must resolve"),
            }
        }
        prop_assert_eq!(GovernanceScopes::from_role("nonexistent-role"), None);
    }

    /// Property 10: Cross-module gate combining `library_resolution`,
    /// `ceiling_audit::audit_declared_purity`, and `GovernanceScopes::attenuate`:
    /// an operator-approved library import passes iff the closure resolves,
    /// its `time.now` requirement satisfies the declared purity ceiling, and
    /// the operator can delegate `MODERATION`.
    #[test]
    fn prop_xmod_ceiling_audit_library_resolution_and_governance_delegation_gate(
        pin_a in 1_u32..=3_u32,
        pin_b in 1_u32..=3_u32,
        declared in arb_purity_level(),
        operator in arb_recognized_scopes(),
    ) {
        let mut reg = MapRegistry::new();
        let Ok(root_m) = parse_manifest("gate-root", "1.0.0", &[("time.now", Some(pin_a))]) else {
            prop_assert!(false, "gate-root parse failed");
            return Ok(());
        };
        let Ok(dep_m) = parse_manifest("gate-dep", "1.0.0", &[("time.now", Some(pin_b))]) else {
            prop_assert!(false, "gate-dep parse failed");
            return Ok(());
        };
        reg.insert("blake3:gr".to_owned(), root_m, vec!["blake3:gd".to_owned()]);
        reg.insert("blake3:gd".to_owned(), dep_m, vec![]);

        let req = ImportRequest {
            importing_world: "world-gate".to_owned(),
            library_name: "gate-root".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "blake3:gr".to_owned(),
            source: ImportSource::Registry,
        };
        let resolved = resolve_import(&reg, &req, None).is_resolved();
        prop_assert_eq!(resolved, pin_a == pin_b);

        let derived = PROVIDER_REGISTRY.min_purity_level_for_name("time.now");
        let purity_ok = audit_declared_purity(&PROVIDER_REGISTRY, &[("time.now", declared)]).is_empty();
        prop_assert_eq!(purity_ok, derived.is_certified() && derived <= declared);

        let delegation_ok = operator.attenuate(GovernanceScopes::MODERATION).is_some();
        prop_assert_eq!(
            delegation_ok,
            operator.contains(GovernanceScopes::DELEGATE) && operator.is_moderator()
        );

        let gate_ok = resolved && purity_ok && delegation_ok;
        prop_assert_eq!(
            gate_ok,
            (pin_a == pin_b)
                && (derived.is_certified() && derived <= declared)
                && operator.contains(GovernanceScopes::DELEGATE)
                && operator.is_moderator()
        );
    }
}
