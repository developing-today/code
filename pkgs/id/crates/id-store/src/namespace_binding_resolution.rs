//! Pure composition of verified leased namespace bindings with upstream policies.
//!
//! The resolver consumes [`OpenedNamespaceBinding`] values, not raw payloads,
//! so records have already passed envelope verification. Each upstream also
//! supplies its authorized publisher-key set; a valid signature from an
//! unauthorized publisher is not a candidate. Network fetch, cache freshness,
//! curation and UI explanation remain separate layers.

use std::collections::BTreeSet;

use id_core::graph::namespace_binding::{
    BindingComparison, LogicalObjectId, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;

use crate::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use crate::resolution_chain::{
    PreparedResolutionCandidate, PreparedResolutionUpstream, QuorumPolicy, select_priority,
    select_quorum,
};

/// One upstream's verified binding records and explicit publisher allowlist.
#[derive(Clone, Copy, Debug)]
pub struct BindingUpstream<'a> {
    /// Stable authority label used in the resolution explanation.
    pub authority: &'a str,
    /// Signed binding records that were already opened and verified.
    pub bindings: &'a [OpenedNamespaceBinding],
    /// Publisher keys admitted by this upstream.
    pub authorized_publishers: &'a BTreeSet<[u8; 32]>,
}

/// All eligible bindings from the first upstream with a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingPriorityMatch {
    /// The first upstream in configured order with eligible bindings.
    pub authority: String,
    /// Every eligible binding from that upstream, sorted by signed envelope ID.
    /// Collisions remain visible; this function never silently chooses a target.
    pub candidates: Vec<OpenedNamespaceBinding>,
}

/// One target asserted by enough distinct upstreams to reach quorum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingQuorumMatch {
    /// The stable logical target asserted by the agreeing upstreams.
    pub target: LogicalObjectId,
    /// Upstreams that assert the target, in configured order.
    pub agreeing_authorities: Vec<String>,
    /// Every matching binding for that target from agreeing upstreams.
    pub candidates: Vec<OpenedNamespaceBinding>,
}

/// Resolve one namespace path with the existing ordered first-match policy.
///
/// Oracle: filter each upstream by namespace, comparison profile/path, live
/// lease and authorized publisher; return all eligible records from the first
/// upstream whose filtered set is non-empty.
pub fn resolve_priority_bindings(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
) -> Result<Option<BindingPriorityMatch>, NameCandidateError> {
    let prepared = prepare_bindings(namespace_id, query, now, upstreams)?;
    Ok(
        select_priority(&prepared).map(|selected| BindingPriorityMatch {
            authority: selected.authority,
            candidates: selected.candidates,
        }),
    )
}

/// Resolve one namespace path with the existing distinct-upstream k-of-n policy.
///
/// Oracle: group eligible bindings by exact `LogicalObjectId`; each upstream
/// contributes one vote per target regardless of its collision count. Keep
/// every candidate in the winning target group and use the shared selector's
/// deterministic priority-index/target-byte tie-break.
pub fn resolve_quorum_bindings(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
    policy: QuorumPolicy,
) -> Result<Option<BindingQuorumMatch>, NameCandidateError> {
    if policy.required() > upstreams.len() {
        return Err(NameCandidateError::Invalid(
            "quorum requires more upstreams than are configured",
        ));
    }
    let prepared = prepare_bindings(namespace_id, query, now, upstreams)?;
    let Some(selected) = select_quorum(&prepared, policy.required()) else {
        return Ok(None);
    };
    let target = LogicalObjectId::from_bytes(&selected.target)
        .map_err(|_| NameCandidateError::Invalid("quorum target is not a logical object ID"))?;
    Ok(Some(BindingQuorumMatch {
        target,
        agreeing_authorities: selected.agreeing_authorities,
        candidates: selected.candidates,
    }))
}

fn prepare_bindings(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
) -> Result<Vec<PreparedResolutionUpstream<OpenedNamespaceBinding>>, NameCandidateError> {
    let query_key = query.comparison_key();
    upstreams
        .iter()
        .map(|upstream| {
            let mut candidates = Vec::new();
            for binding in upstream.bindings {
                let record = binding.binding();
                if !upstream
                    .authorized_publishers
                    .contains(&binding.envelope().body.key)
                    || record.namespace_id != *namespace_id
                    || !binding.is_live(now)
                {
                    continue;
                }
                let profile = match record.comparison {
                    BindingComparison::Exact => ComparisonProfile::Exact,
                    BindingComparison::NfkcCaseFold => ComparisonProfile::NfkcCaseFold,
                };
                if profile != query.profile() {
                    continue;
                }
                let binding_path = NamePath::new(record.path_components.clone(), profile)?;
                if binding_path.comparison_key() != query_key {
                    continue;
                }
                candidates.push(PreparedResolutionCandidate {
                    target: record.target.as_bytes().to_vec(),
                    order_key: binding.id().content_id().digest().to_vec(),
                    value: binding.clone(),
                });
            }
            candidates.sort_by(|left, right| left.order_key.cmp(&right.order_key));
            Ok(PreparedResolutionUpstream {
                authority: upstream.authority.to_owned(),
                candidates,
            })
        })
        .collect()
}
