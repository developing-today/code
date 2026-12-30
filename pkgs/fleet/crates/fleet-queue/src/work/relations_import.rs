//! DEP-04 adapter/importer consumer (#17636, slice of #9208): the
//! pass that feeds GitHub's native relationships into the
//! [`super::relations`] model.
//!
//! The model already maps one native link fact to the one edge it
//! imports as ([`super::relations::native_link_edge_spec`], DEP-04
//! §4.1/§4.2). What was missing is the consumer: a source-adapter
//! interface over native relationship reads, and the import pass
//! that applies the model's rules over a whole read — cycle
//! prevention on hard `blocks` (§5.1 of DEP-03), one-side import (a
//! link is written only by the import of the issue it is a fact
//! about), and resolved-history preservation (DEP-04 §5.2: an edge
//! that disappears upstream is recorded as resolved, never silently
//! dropped).
//!
//! The pass is pure: it reads through the adapter trait and returns
//! a report of the rows it would write. Storage stays with the
//! caller, and the pass is read-only against GitHub by construction
//! — the trait has no write surface at all.

use std::collections::{HashMap, HashSet};

use super::relations::{
    BLOCKS_REACH_DEFAULT_BOUND, CanonicalEdge, Edge, EdgeEnd, EdgeStatus, NativeEdgeSpec,
    NativeImportMode, NativeLink, Provenance, Relation, RelationError, Resolution,
    check_blocks_insert, increment_decimal, native_link_edge_spec, transition,
};

/// A source of native relationship facts about one issue at a time.
///
/// The GitHub read itself (issue dependencies `blocked_by` /
/// `blocking`, sub-issue parent/child edges, Project hierarchy) is
/// one implementation of this interface; tests drive
/// [`FixtureNativeSource`], whose facts are shaped exactly like the
/// GitHub-shaped facts the real adapter returns — a [`NativeLink`]
/// per native fact about the issue. Implementations are read-only:
/// importing never mirrors anything back to the provider.
pub trait NativeRelationSource {
    /// The native link facts about `task`, as the provider states
    /// them. An issue with no native links yields an empty vec.
    fn native_links(&self, task: &EdgeEnd) -> Result<Vec<NativeLink>, RelationError>;
}

/// The fixture adapter: native facts keyed by the issue's
/// [`EdgeEnd::key`], in the shape the GitHub adapter produces.
/// Unknown issues have no facts.
#[derive(Debug, Default, Clone)]
pub struct FixtureNativeSource {
    by_task_key: HashMap<String, Vec<NativeLink>>,
}

impl FixtureNativeSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the native facts GitHub states about `task`.
    pub fn add(&mut self, task: &EdgeEnd, links: Vec<NativeLink>) {
        self.by_task_key.insert(task.key(), links);
    }
}

impl NativeRelationSource for FixtureNativeSource {
    fn native_links(&self, task: &EdgeEnd) -> Result<Vec<NativeLink>, RelationError> {
        Ok(self
            .by_task_key
            .get(&task.key())
            .cloned()
            .unwrap_or_default())
    }
}

/// Caller-stamped context for one import pass: who is importing,
/// when, and where edge-id allocation starts. The importer stamps
/// `provenance.source_ref` per edge (the native fact the row derives
/// from); the rest of the provenance is the caller's, unchanged.
#[derive(Debug, Clone)]
pub struct ImportContext {
    pub provenance: Provenance,
    /// RFC 3339 timestamp stamped on every row the pass writes.
    pub at: String,
    /// The first edge id this pass may allocate, as a decimal; the
    /// pass allocates sequentially from here for admitted edges.
    pub first_edge_id: u64,
}

/// One imported edge the pass refused, with the refusal. Cycle
/// prevention names the offending edge here rather than failing the
/// whole pass: the rest of the import still lands, and the report is
/// the evidence an operator (or a later slice's storage writer)
/// acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedImport {
    /// The edge spec that was refused.
    pub spec: NativeEdgeSpec,
    /// Why: `dependency_cycle` carries the closing path as its
    /// detail, so the offending edges are named by their keys.
    pub error: RelationError,
}

/// The outcome of one import pass over one issue's native facts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Newly admitted active edges, ready to write.
    pub admitted: Vec<Edge>,
    /// Canonical edges the import restated that are already active
    /// in the committed graph; no row is written for these.
    pub already_present: Vec<CanonicalEdge>,
    /// Imported edges refused by the model's rules (cycle
    /// prevention, validation), each with its reason.
    pub rejected: Vec<RejectedImport>,
    /// Previously imported active edges about this issue whose
    /// native fact is gone upstream, returned in their resolved
    /// form: history is preserved as a resolution, never dropped.
    pub resolved: Vec<Edge>,
    /// Native facts that import no edge and are recorded as
    /// unmapped instead (today: a duplicate closed with no target
    /// named, DEP-04 §4.4). The storage writer records the
    /// `dep_import_unmapped` event for these.
    pub unmapped: usize,
}

/// Run one import pass: read `task`'s native facts from `source`,
/// map each through the model's §4.1 mapping, and apply the model's
/// rules against the `committed` edges.
///
/// Admission order is the source's fact order; hard-`blocks` cycle
/// checks run against the committed graph plus every edge admitted
/// earlier in the same pass, so a cycle that only closes across two
/// facts of one import is still refused. Edges already active are
/// restated, not rewritten. After admission, every committed
/// *imported* active edge about `task` whose canonical form this
/// pass did not restate is returned resolved (reason
/// `native_link_removed_upstream`) — that is the recheck model of
/// DEP-04 §4.3/§5.2, not a deletion.
pub fn import_native_links(
    committed: &[Edge],
    task: &EdgeEnd,
    source: &dyn NativeRelationSource,
    mode: NativeImportMode,
    context: &ImportContext,
) -> Result<ImportReport, RelationError> {
    let links = source.native_links(task)?;
    let mut report = ImportReport::default();
    if mode == NativeImportMode::Off {
        return Ok(report);
    }
    let mut next_edge_id = context.first_edge_id;
    let mut used_edge_ids: HashSet<String> =
        committed.iter().map(|edge| edge.edge_id.clone()).collect();
    // The graph the cycle check reads: committed plus this pass's
    // admissions, in admission order.
    let mut graph: Vec<Edge> = committed.to_vec();
    // Canonical forms this pass restated (admitted or already
    // present); anything imported-and-active owned by `task` outside
    // this set has disappeared upstream.
    let mut restated: Vec<CanonicalEdge> = Vec::new();
    let owner_source_ref = format!("native-import:{}", task.key());

    for link in &links {
        if matches!(link, NativeLink::DuplicateUnnamed) {
            report.unmapped += 1;
            continue;
        }
        let Some(spec) = native_link_edge_spec(task, link, mode)? else {
            // Facts imported from the other side (Blocks, SubIssue),
            // prose (never an edge), and everything in Off mode.
            continue;
        };
        if graph
            .iter()
            .any(|edge| edge.status == EdgeStatus::Active && edge.canonical() == spec.canonical)
        {
            restated.push(spec.canonical.clone());
            report.already_present.push(spec.canonical.clone());
            continue;
        }
        let edge_id_str = next_edge_id.to_string();
        if used_edge_ids.contains(&edge_id_str) {
            return Err(RelationError::InvalidSchema {
                detail: format!(
                    "first_edge_id allocation collides with committed edge_id {edge_id_str}"
                ),
            });
        }
        let mut provenance = context.provenance.clone();
        provenance.source_ref = Some(owner_source_ref.clone());
        let candidate = Edge {
            edge_id: edge_id_str.clone(),
            revision: "1".to_string(),
            relation: spec.canonical.relation,
            role: spec.canonical.role,
            source: spec.canonical.source.clone(),
            target: spec.canonical.target.clone(),
            source_key: spec.canonical.source.key(),
            hardness: spec.hardness,
            status: EdgeStatus::Active,
            reason_code: spec.origin,
            certainty: spec.certainty,
            provenance,
            created_at: context.at.clone(),
            updated_at: context.at.clone(),
            resolution: None,
        };
        if let Err(error) = candidate.validate() {
            report.rejected.push(RejectedImport {
                spec: spec.clone(),
                error,
            });
            continue;
        }
        if candidate.gates_readiness() {
            // Only an active hard `blocks` edge gates readiness, so
            // this is exactly the cycle-prevention surface.
            if let Err(error) = check_blocks_insert(
                &graph,
                &candidate.source_key,
                &candidate.target.key(),
                BLOCKS_REACH_DEFAULT_BOUND,
            ) {
                report.rejected.push(RejectedImport { spec, error });
                continue;
            }
        }
        next_edge_id = next_edge_id
            .checked_add(1)
            .ok_or_else(|| RelationError::InvalidSchema {
                detail: "edge_id allocation overflow".to_string(),
            })?;
        used_edge_ids.insert(edge_id_str);
        restated.push(spec.canonical);
        graph.push(candidate.clone());
        report.admitted.push(candidate);
    }

    // Resolved-history preservation: only imported edges owned by
    // `task`'s one-side import pass that were not restated are
    // resolved; edges owned by the opposite endpoint are left
    // untouched.
    for edge in committed {
        if edge.status != EdgeStatus::Active
            || edge.reason_code != super::relations::EdgeOrigin::Imported
        {
            continue;
        }
        if !is_owned_imported_edge(edge, task, &owner_source_ref) {
            continue;
        }
        if restated.contains(&edge.canonical()) {
            continue;
        }
        transition(Some(EdgeStatus::Active), EdgeStatus::Resolved)?;
        let mut resolved = edge.clone();
        resolved.status = EdgeStatus::Resolved;
        resolved.revision = increment_decimal(&edge.revision);
        resolved.updated_at = context.at.clone();
        resolved.resolution = Some(Resolution {
            reason: "native_link_removed_upstream".to_string(),
            evidence_ref: Some(owner_source_ref.clone()),
            override_: false,
            expires_at: None,
            successor_edge_id: None,
        });
        resolved.validate()?;
        report.resolved.push(resolved);
    }

    Ok(report)
}

/// Returns true iff `edge` belongs to `task`'s one-side import pass.
fn is_owned_imported_edge(edge: &Edge, task: &EdgeEnd, owner_source_ref: &str) -> bool {
    if let Some(source_ref) = edge.provenance.source_ref.as_deref() {
        if source_ref.starts_with("native-import:") {
            return source_ref == owner_source_ref;
        }
    }
    match edge.relation {
        Relation::Blocks | Relation::Hierarchy => edge.target == *task,
        Relation::Duplicates => edge.source == *task || edge.target == *task,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::contracts::WorkRef;
    use super::super::relations::{
        Certainty, EdgeOrigin, ExternalRef, Hardness, LOCAL_AUTHORITY_ID, Provider, Relation,
        ResourceKind, active_hard_blocker_count,
    };
    use super::*;

    fn work(id: &str) -> EdgeEnd {
        EdgeEnd::FleetWork(WorkRef::new(LOCAL_AUTHORITY_ID, id).unwrap())
    }

    /// A native GitHub issue end as the importer receives it: native
    /// links always carry the provider's node id, and `Edge::validate`
    /// refuses a verified edge whose external end lacks one.
    fn issue(repository: &str, number: &str) -> EdgeEnd {
        EdgeEnd::External(ExternalRef {
            provider: Provider::Github,
            repository: repository.to_string(),
            resource_kind: ResourceKind::Issue,
            number: number.to_string(),
            node_id: Some(format!("I_{number}")),
        })
    }

    fn context(first_edge_id: u64) -> ImportContext {
        ImportContext {
            provenance: Provenance {
                principal_ref: "principal:test".to_string(),
                actor_ref: Some("agent:test".to_string()),
                session_ref: None,
                operation_id: Some("op-import".to_string()),
                source_ref: None,
            },
            at: "2026-11-30T12:00:00Z".to_string(),
            first_edge_id,
        }
    }

    fn hard_blocks(edge_id: &str, source: EdgeEnd, target: EdgeEnd) -> Edge {
        let source_key = source.key();
        Edge {
            edge_id: edge_id.to_string(),
            revision: "1".to_string(),
            relation: Relation::Blocks,
            role: None,
            source,
            target,
            source_key,
            hardness: Hardness::Hard,
            status: EdgeStatus::Active,
            reason_code: EdgeOrigin::Explicit,
            certainty: Certainty::Asserted,
            provenance: context(1).provenance,
            created_at: "2026-11-30T11:00:00Z".to_string(),
            updated_at: "2026-11-30T11:00:00Z".to_string(),
            resolution: None,
        }
    }

    #[test]
    fn dep04_import_rejects_hard_cycle_and_names_offending_edges() {
        // Oracle: #17636 acceptance (a) / DEP-03 §5.1 — a fixture
        // graph whose import would close a hard cycle is rejected
        // with the offending edges named (the closing path's keys).
        // Committed: 1 blocks 2, 2 blocks 3. Importing "1 is blocked
        // by 3" in enforce mode proposes 3 blocks 1, closing 1→2→3→1.
        let committed = vec![
            hard_blocks("1", work("1"), work("2")),
            hard_blocks("2", work("2"), work("3")),
        ];
        let mut source = FixtureNativeSource::new();
        source.add(&work("1"), vec![NativeLink::BlockedBy(work("3"))]);
        let report = import_native_links(
            &committed,
            &work("1"),
            &source,
            NativeImportMode::Enforce,
            &context(10),
        )
        .unwrap();
        assert!(report.admitted.is_empty());
        assert_eq!(report.rejected.len(), 1);
        let rejection = &report.rejected[0];
        assert_eq!(rejection.error.code(), "dependency_cycle");
        let detail = format!("{}", rejection.error);
        for key in [work("1").key(), work("2").key(), work("3").key()] {
            assert!(
                detail.contains(&key),
                "cycle evidence names {key}: {detail}"
            );
        }
        assert_eq!(rejection.spec.canonical.source, work("3"));
        assert_eq!(rejection.spec.canonical.target, work("1"));
    }

    #[test]
    fn dep04_import_parent_child_is_hierarchy_never_hard_blocker() {
        // Oracle: #17636 acceptance (b) / DEP-04 §3.1+§6.1 — parent/
        // child fixture edges import as hierarchy, never as hard
        // blockers, even in enforce mode.
        let mut source = FixtureNativeSource::new();
        source.add(
            &work("2"),
            vec![NativeLink::Parent(issue("developing-today/code", "100"))],
        );
        let report = import_native_links(
            &[],
            &work("2"),
            &source,
            NativeImportMode::Enforce,
            &context(1),
        )
        .unwrap();
        assert_eq!(report.admitted.len(), 1);
        let edge = &report.admitted[0];
        assert_eq!(edge.relation, Relation::Hierarchy);
        assert_eq!(edge.hardness, Hardness::Soft);
        assert!(!edge.gates_readiness());
        assert_eq!(active_hard_blocker_count(&report.admitted), 0);
        assert_eq!(edge.reason_code, EdgeOrigin::Imported);
        assert_eq!(edge.certainty, Certainty::Verified);
    }

    #[test]
    fn dep04_import_absent_edge_is_preserved_as_resolved_history() {
        // Oracle: #17636 acceptance (c) / DEP-04 §5.2 — an edge
        // present in import N and absent in import N+1 is preserved
        // as resolved history, not silently dropped.
        let mut first = FixtureNativeSource::new();
        first.add(&work("5"), vec![NativeLink::BlockedBy(work("4"))]);
        let pass_n = import_native_links(
            &[],
            &work("5"),
            &first,
            NativeImportMode::Shadow,
            &context(1),
        )
        .unwrap();
        assert_eq!(pass_n.admitted.len(), 1);

        let empty = FixtureNativeSource::new();
        let pass_n1 = import_native_links(
            &pass_n.admitted,
            &work("5"),
            &empty,
            NativeImportMode::Shadow,
            &context(2),
        )
        .unwrap();
        assert!(pass_n1.admitted.is_empty());
        assert_eq!(pass_n1.resolved.len(), 1);
        let resolved = &pass_n1.resolved[0];
        assert_eq!(resolved.edge_id, pass_n.admitted[0].edge_id);
        assert_eq!(resolved.status, EdgeStatus::Resolved);
        assert_eq!(resolved.revision, "2");
        assert_eq!(
            resolved.resolution.as_ref().unwrap().reason,
            "native_link_removed_upstream"
        );
        assert!(!resolved.gates_readiness());
    }

    #[test]
    fn dep04_import_advisory_edges_do_not_affect_eligibility() {
        // Oracle: #17636 acceptance (d) / DEP-04 §4.2 — advisory
        // imports (shadow-mode blockers, hierarchy, duplicates)
        // land as edges but never gate readiness: the target's hard
        // blocker count stays zero.
        let mut source = FixtureNativeSource::new();
        source.add(
            &work("8"),
            vec![
                NativeLink::BlockedBy(work("7")),
                NativeLink::Parent(work("6")),
                NativeLink::DuplicateOf(work("9")),
                NativeLink::DuplicateUnnamed,
            ],
        );
        let report = import_native_links(
            &[],
            &work("8"),
            &source,
            NativeImportMode::Shadow,
            &context(1),
        )
        .unwrap();
        assert_eq!(report.admitted.len(), 3);
        assert_eq!(report.unmapped, 1);
        assert!(report.admitted.iter().all(|edge| !edge.gates_readiness()));
        assert_eq!(active_hard_blocker_count(&report.admitted), 0);
    }

    #[test]
    fn dep04_import_restates_active_edge_without_rewriting() {
        // Oracle: DEP-04 §4.3 recheck — re-importing a fact that is
        // already active writes no new row and resolves nothing.
        let mut source = FixtureNativeSource::new();
        source.add(&work("5"), vec![NativeLink::BlockedBy(work("4"))]);
        let pass = import_native_links(
            &[],
            &work("5"),
            &source,
            NativeImportMode::Shadow,
            &context(1),
        )
        .unwrap();
        let again = import_native_links(
            &pass.admitted,
            &work("5"),
            &source,
            NativeImportMode::Shadow,
            &context(2),
        )
        .unwrap();
        assert!(again.admitted.is_empty());
        assert_eq!(again.already_present.len(), 1);
        assert!(again.resolved.is_empty());
    }

    #[test]
    fn dep04_import_other_endpoint_does_not_resolve_peer_owned_edge() {
        // Importing the blocker (`work("4")`) must not resolve the
        // imported `4 blocks 5` edge owned by `work("5")`'s one-side
        // `BlockedBy` import.
        let mut target_source = FixtureNativeSource::new();
        target_source.add(&work("5"), vec![NativeLink::BlockedBy(work("4"))]);
        let pass_target = import_native_links(
            &[],
            &work("5"),
            &target_source,
            NativeImportMode::Enforce,
            &context(1),
        )
        .unwrap();
        assert_eq!(pass_target.admitted.len(), 1);

        let mut blocker_source = FixtureNativeSource::new();
        blocker_source.add(&work("4"), vec![NativeLink::Blocks(work("5"))]);
        let pass_blocker = import_native_links(
            &pass_target.admitted,
            &work("4"),
            &blocker_source,
            NativeImportMode::Enforce,
            &context(2),
        )
        .unwrap();
        assert!(pass_blocker.admitted.is_empty());
        assert!(pass_blocker.resolved.is_empty());
    }

    #[test]
    fn dep04_import_off_mode_does_not_resolve_committed_imported_edges() {
        let mut source = FixtureNativeSource::new();
        source.add(&work("5"), vec![NativeLink::BlockedBy(work("4"))]);
        let pass_on = import_native_links(
            &[],
            &work("5"),
            &source,
            NativeImportMode::Shadow,
            &context(1),
        )
        .unwrap();
        assert_eq!(pass_on.admitted.len(), 1);

        let pass_off = import_native_links(
            &pass_on.admitted,
            &work("5"),
            &source,
            NativeImportMode::Off,
            &context(2),
        )
        .unwrap();
        assert!(pass_off.admitted.is_empty());
        assert!(pass_off.resolved.is_empty());
    }

    #[test]
    fn dep04_import_rejects_edge_id_collision_with_committed_graph() {
        let committed = vec![hard_blocks("10", work("1"), work("2"))];
        let mut source = FixtureNativeSource::new();
        source.add(&work("5"), vec![NativeLink::BlockedBy(work("4"))]);
        let err = import_native_links(
            &committed,
            &work("5"),
            &source,
            NativeImportMode::Shadow,
            &context(10),
        )
        .unwrap_err();
        assert_eq!(err.code(), "invalid_schema");
    }
}
