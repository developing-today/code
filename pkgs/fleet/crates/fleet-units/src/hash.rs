//! Canonical `fu-hash/1` Merkle input hashing.
//!
//! All framing is length-prefixed ASCII so paths containing spaces, newlines,
//! or colons cannot collide with record delimiters.
//!
//! Digest formulas:
//! - `comp(entries) = sha256("fu-comp/1\0" || for (path,entry) sorted bytewise:
//!    mode_octal6 " " oid_hex " " len(path) ":" path "\n")`
//! - `own_hash(u)   = sha256("fu-own/1\0" || object_format "\n"
//!    "recipe " sha256(canonical_recipe) "\n"
//!    "own " comp(own) "\n"
//!    "lock " comp(lockfiles) "\n"
//!    "tool " comp(tooling) "\n"
//!    "iac " comp(iac_inputs) "\n"
//!    for name in sorted(uses_shared ∪ affects_all): "shared " name " " comp(shared) "\n")`
//! - `input_hash(u) = sha256("fu-hash/1\0" || own_hash(u) "\n"
//!    for dep in sorted(depends_on): "dep " dep " " input_hash(dep) "\n")`

use crate::glob::{Glob, any_match, compile_all};
use crate::model::{Registry, SharedAffects, Unit};
use crate::snapshot::{ObjectFormat, Snapshot, SymlinkOutcome, TreeEntry};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Lowercase hex encoding of a byte slice.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// SHA-256 hex digest of raw bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

/// Hash a sorted map of `(path, entry)` pairs with length-prefixed framing.
pub fn component_hash(entries: &BTreeMap<String, &TreeEntry>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"fu-comp/1\0");
    for (path, entry) in entries {
        let mode = entry.mode_octal6();
        let len_str = path.len().to_string();
        hasher.update(mode.as_bytes());
        hasher.update(b" ");
        hasher.update(entry.oid.as_bytes());
        hasher.update(b" ");
        hasher.update(len_str.as_bytes());
        hasher.update(b":");
        hasher.update(path.as_bytes());
        hasher.update(b"\n");
    }
    hex_encode(&hasher.finalize())
}

/// Hash the canonical recipe subset of a unit so changes to how/where a unit
/// is built or deployed reselect it, while owner/verify/migration edits do not.
pub fn recipe_hash(unit: &Unit) -> String {
    let recipe = json!({
        "artifact": {
            "identity": unit.artifact.identity,
            "name": unit.artifact.name,
            "type": unit.artifact.artifact_type,
        },
        "build": {
            "remote_only": unit.build.remote_only,
            "target": unit.build.target,
            "tool": unit.build.tool,
        },
        "destination": {
            "channel": unit.destination.channel,
            "class": unit.destination.class,
            "environment": unit.destination.environment,
            "serialize_key": unit.destination.serialize_key,
        },
        "kind": unit.kind.as_str(),
        "tags": {
            "prefix": unit.tags.prefix,
        },
        "test": {
            "registry": unit.test.registry,
            "suite": unit.test.suite,
        },
    });
    // serde_json serializes BTreeMap-backed objects with sorted keys and no whitespace.
    let canonical = serde_json::to_vec(&recipe).expect("canonical recipe JSON serialization");
    sha256_hex(&canonical)
}

/// Computed hashes and component breakdown for a single unit at a snapshot.
#[derive(Debug, Clone)]
pub struct UnitHashes {
    pub own_hash: String,
    pub input_hash: String,
    pub own_comp: String,
    pub lock_comp: String,
    pub tool_comp: String,
    pub iac_comp: String,
    pub shared_comps: BTreeMap<String, String>,
    pub own_entries: BTreeMap<String, (u32, String)>,
    pub lock_entries: BTreeMap<String, (u32, String)>,
    pub tool_entries: BTreeMap<String, (u32, String)>,
    pub iac_entries: BTreeMap<String, (u32, String)>,
    pub shared_entries: BTreeMap<String, BTreeMap<String, (u32, String)>>,
    pub symlink_entries: BTreeMap<String, (u32, String)>,
    pub dangling_symlinks: Vec<(String, String)>,
    pub direct_matched_count: usize,
}

/// Collected deterministic performance counters from matching.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchStats {
    pub glob_evals: usize,
    pub files_scanned: usize,
}

fn collect_matching<'a>(
    globs: &[Glob],
    sorted_paths: &[&str],
    snapshot: &'a Snapshot,
    excludes: &[Glob],
    masked: &BTreeSet<&str>,
    stats: &mut MatchStats,
) -> BTreeMap<String, &'a TreeEntry> {
    let mut out = BTreeMap::new();
    for g in globs {
        let (start, end) = g.candidate_range(sorted_paths);
        for &p in &sorted_paths[start..end] {
            stats.glob_evals += 1;
            if masked.contains(p) {
                continue;
            }
            if g.matches(p) && !any_match(excludes, p) {
                if let Some(entry) = snapshot.entries.get(p) {
                    out.insert(p.to_string(), entry);
                }
            }
        }
    }
    out
}

fn expand_symlinks<'a>(
    entries: &mut BTreeMap<String, &'a TreeEntry>,
    snapshot: &'a Snapshot,
    symlink_entries: &mut BTreeMap<String, (u32, String)>,
    dangling: &mut Vec<(String, String)>,
) {
    let links: Vec<String> = entries
        .iter()
        .filter(|(_, e)| e.is_symlink())
        .map(|(p, _)| p.clone())
        .collect();
    for link_path in links {
        match snapshot.resolve_symlink_targets(&link_path) {
            SymlinkOutcome::Resolved(targets) => {
                for t in targets {
                    if let Some(te) = snapshot.entries.get(&t) {
                        symlink_entries.insert(t.clone(), (te.mode, te.oid.clone()));
                        entries.insert(t, te);
                    }
                }
            }
            SymlinkOutcome::Dangling(detail) => {
                dangling.push((link_path, detail));
            }
        }
    }
}

/// Compute `own_hash`, `input_hash`, and component breakdowns for all units in
/// topological order (dependencies first). Assumes `registry` has passed validation.
pub fn compute_all_hashes(
    registry: &Registry,
    snapshot: &Snapshot,
    topo_order: &[String],
) -> (BTreeMap<String, UnitHashes>, MatchStats) {
    let sorted_paths = snapshot.sorted_paths();
    let mut stats = MatchStats {
        glob_evals: 0,
        files_scanned: sorted_paths.len(),
    };

    let bot_globs = compile_all(&registry.defaults.bot_globs).expect("validated bot_globs");
    let default_mirrors =
        compile_all(&registry.defaults.mirror_files).expect("validated mirror_files");
    let ignored_globs =
        compile_all(&registry.defaults.ignored_globs).expect("validated ignored_globs");

    let mut global_masked: BTreeSet<&str> = BTreeSet::new();
    let mut global_ignored: BTreeSet<&str> = BTreeSet::new();
    for g in bot_globs.iter().chain(default_mirrors.iter()) {
        let (s, e) = g.candidate_range(&sorted_paths);
        for &p in &sorted_paths[s..e] {
            stats.glob_evals += 1;
            if g.matches(p) {
                global_masked.insert(p);
            }
        }
    }
    for g in &ignored_globs {
        let (s, e) = g.candidate_range(&sorted_paths);
        for &p in &sorted_paths[s..e] {
            stats.glob_evals += 1;
            if g.matches(p) {
                global_ignored.insert(p);
            }
        }
    }

    // Memoize shared sets once across all units (subtracting global masked/ignored).
    let mut shared_base: BTreeMap<String, (BTreeMap<String, &TreeEntry>, String)> = BTreeMap::new();
    let mut shared_all_names: Vec<String> = Vec::new();
    let mut shared_masked = global_masked.clone();
    shared_masked.extend(global_ignored.iter().copied());

    for (name, sset) in &registry.shared {
        if matches!(sset.affects, SharedAffects::All) {
            shared_all_names.push(name.clone());
        }
        let globs = compile_all(&sset.globs).expect("validated shared globs");
        let empty_excl: Vec<Glob> = Vec::new();
        let matched = collect_matching(
            &globs,
            &sorted_paths,
            snapshot,
            &empty_excl,
            &shared_masked,
            &mut stats,
        );
        let digest = component_hash(&matched);
        shared_base.insert(name.clone(), (matched, digest));
    }

    let unit_by_id: BTreeMap<&str, &Unit> =
        registry.units.iter().map(|u| (u.id.as_str(), u)).collect();
    let mut results: BTreeMap<String, UnitHashes> = BTreeMap::new();

    for uid in topo_order {
        let unit = unit_by_id[uid.as_str()];
        let excludes = compile_all(&unit.excludes).expect("validated excludes");
        let keep_ignored = compile_all(&unit.keep_ignored).expect("validated keep_ignored");
        let unit_mirrors = compile_all(&unit.mirror_files).expect("validated mirror_files");

        // Build per-unit masked set: global bot/mirror + unit mirror + (ignored - keep_ignored).
        let mut masked: BTreeSet<&str> = global_masked.clone();
        for g in &unit_mirrors {
            let (s, e) = g.candidate_range(&sorted_paths);
            for &p in &sorted_paths[s..e] {
                stats.glob_evals += 1;
                if g.matches(p) {
                    masked.insert(p);
                }
            }
        }
        for &p in &global_ignored {
            if !any_match(&keep_ignored, p) {
                masked.insert(p);
            }
        }

        let path_globs = compile_all(&unit.paths).expect("validated paths");
        let lock_globs = compile_all(&unit.lockfiles).expect("validated lockfiles");
        let tool_globs = compile_all(&unit.tooling).expect("validated tooling");
        let iac_globs = compile_all(&unit.iac_inputs).expect("validated iac_inputs");

        let mut own_map = collect_matching(
            &path_globs,
            &sorted_paths,
            snapshot,
            &excludes,
            &masked,
            &mut stats,
        );
        let mut lock_map = collect_matching(
            &lock_globs,
            &sorted_paths,
            snapshot,
            &excludes,
            &masked,
            &mut stats,
        );
        let mut tool_map = collect_matching(
            &tool_globs,
            &sorted_paths,
            snapshot,
            &excludes,
            &masked,
            &mut stats,
        );
        let mut iac_map = collect_matching(
            &iac_globs,
            &sorted_paths,
            snapshot,
            &excludes,
            &masked,
            &mut stats,
        );

        let mut symlink_entries = BTreeMap::new();
        let mut dangling_symlinks = Vec::new();
        expand_symlinks(
            &mut own_map,
            snapshot,
            &mut symlink_entries,
            &mut dangling_symlinks,
        );
        expand_symlinks(
            &mut lock_map,
            snapshot,
            &mut symlink_entries,
            &mut dangling_symlinks,
        );
        expand_symlinks(
            &mut tool_map,
            snapshot,
            &mut symlink_entries,
            &mut dangling_symlinks,
        );
        expand_symlinks(
            &mut iac_map,
            snapshot,
            &mut symlink_entries,
            &mut dangling_symlinks,
        );
        dangling_symlinks.sort();
        dangling_symlinks.dedup();

        let direct_matched_count = own_map.len() + lock_map.len() + tool_map.len() + iac_map.len();
        let own_comp = component_hash(&own_map);
        let lock_comp = component_hash(&lock_map);
        let tool_comp = component_hash(&tool_map);
        let iac_comp = component_hash(&iac_map);

        let mut used_shared: BTreeSet<String> = unit.uses_shared.iter().cloned().collect();
        for n in &shared_all_names {
            used_shared.insert(n.clone());
        }

        let mut shared_comps = BTreeMap::new();
        let mut shared_entries = BTreeMap::new();
        for sname in &used_shared {
            let (base_map, base_digest) = &shared_base[sname];
            if excludes.is_empty() && keep_ignored.is_empty() {
                shared_comps.insert(sname.clone(), base_digest.clone());
                shared_entries.insert(
                    sname.clone(),
                    base_map
                        .iter()
                        .map(|(p, e)| (p.clone(), (e.mode, e.oid.clone())))
                        .collect(),
                );
            } else {
                let filtered: BTreeMap<String, &TreeEntry> = base_map
                    .iter()
                    .filter(|(p, _)| !any_match(&excludes, p) && !masked.contains(p.as_str()))
                    .map(|(p, e)| (p.clone(), *e))
                    .collect();
                shared_comps.insert(sname.clone(), component_hash(&filtered));
                shared_entries.insert(
                    sname.clone(),
                    filtered
                        .iter()
                        .map(|(p, e)| (p.clone(), (e.mode, e.oid.clone())))
                        .collect(),
                );
            }
        }

        let own_hash = hash_own(
            snapshot.object_format,
            &recipe_hash(unit),
            &own_comp,
            &lock_comp,
            &tool_comp,
            &iac_comp,
            &shared_comps,
        );

        let mut dep_ids: Vec<&str> = unit.depends_on.iter().map(String::as_str).collect();
        dep_ids.sort();
        dep_ids.dedup();
        let input_hash = hash_input(&own_hash, &dep_ids, &results);

        let to_owned = |m: BTreeMap<String, &TreeEntry>| {
            m.into_iter()
                .map(|(p, e)| (p, (e.mode, e.oid.clone())))
                .collect()
        };

        results.insert(
            uid.clone(),
            UnitHashes {
                own_hash,
                input_hash,
                own_comp,
                lock_comp,
                tool_comp,
                iac_comp,
                shared_comps,
                own_entries: to_owned(own_map),
                lock_entries: to_owned(lock_map),
                tool_entries: to_owned(tool_map),
                iac_entries: to_owned(iac_map),
                shared_entries,
                symlink_entries,
                dangling_symlinks,
                direct_matched_count,
            },
        );
    }

    (results, stats)
}

fn hash_own(
    format: ObjectFormat,
    recipe: &str,
    own_comp: &str,
    lock_comp: &str,
    tool_comp: &str,
    iac_comp: &str,
    shared_comps: &BTreeMap<String, String>,
) -> String {
    let mut h = Sha256::new();
    h.update(b"fu-own/1\0");
    h.update(format.as_str().as_bytes());
    h.update(b"\nrecipe ");
    h.update(recipe.as_bytes());
    h.update(b"\nown ");
    h.update(own_comp.as_bytes());
    h.update(b"\nlock ");
    h.update(lock_comp.as_bytes());
    h.update(b"\ntool ");
    h.update(tool_comp.as_bytes());
    h.update(b"\niac ");
    h.update(iac_comp.as_bytes());
    h.update(b"\n");
    for (name, digest) in shared_comps {
        h.update(b"shared ");
        h.update(name.as_bytes());
        h.update(b" ");
        h.update(digest.as_bytes());
        h.update(b"\n");
    }
    hex_encode(&h.finalize())
}

fn hash_input(
    own_hash: &str,
    sorted_deps: &[&str],
    computed: &BTreeMap<String, UnitHashes>,
) -> String {
    let mut h = Sha256::new();
    h.update(b"fu-hash/1\0");
    h.update(own_hash.as_bytes());
    h.update(b"\n");
    for dep in sorted_deps {
        h.update(b"dep ");
        h.update(dep.as_bytes());
        h.update(b" ");
        h.update(computed[*dep].input_hash.as_bytes());
        h.update(b"\n");
    }
    hex_encode(&h.finalize())
}
