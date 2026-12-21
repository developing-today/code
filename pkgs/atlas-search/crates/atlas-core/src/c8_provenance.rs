//! C8 error-driven investigation — provenance joins (design slice
//! C8-E, developing-today/code#9576, follow-on #16674).
//!
//! The fingerprint core ([`crate::c8_fingerprint`]) is deliberately
//! seam-independent: it assembles findings but performs no live
//! commit/PR/issue joins. This module is the join itself — design
//! §5 step 4: build only evidenced relations (commit → PR → issue,
//! plus worktree/session/queue-attempt context from #9073–#9075 and
//! queue history when present), each edge recording its source and,
//! for inferred edges, its confidence (§3: inferred links always
//! carry confidence and provenance).
//!
//! Like the core, this module fetches nothing. A gatherer reads the
//! live interfaces (GitHub's PR/commit records, the fleet queue's
//! history) into the plain records below; the join over those
//! records is pure and deterministic, so the design's investigation
//! model test exercises it against a fixture event graph. What the
//! join adds over the core's assembly is the *derivation* of the
//! edges from gathered records:
//!
//! - commit → PR is **exact** when the source itself states the
//!   relation: the commit is in the PR's commit list, or the PR's
//!   recorded merge commit is the commit. The edge's `source` names
//!   which interface stated it.
//! - PR → issue is **exact** when the PR carries an explicit link
//!   (a closing/refs keyword over the issue reference, per §3's
//!   explicit-link extraction); a bare mention is **inferred**
//!   ([`MENTION_CONFIDENCE`]) — a mention is a retrieval hint, not
//!   a statement that the PR addresses the issue.
//! - Queue context edges are exact when a queue task's payload
//!   names the issue or PR; the claiming session is an exact edge
//!   when the queue history records it. A provenance field that is
//!   absent (no session on the claim, no task for the issue) is
//!   recorded as **unavailable** — a preserved gap, never an
//!   inferred value (design §6, and the C8 delivery table: where
//!   the exact #9073–#9075 field is not yet available, record
//!   "unavailable" rather than inventing a parallel field).
//! - A target outside the caller's authorized scope terminates
//!   the chain **silently**: no edge, and no gap that names or
//!   counts it (§3/§6 — an excluded target is not represented by a
//!   discoverable placeholder).
//!
//! A commit with no evidenced PR, and a PR with no evidenced
//! issue, keep their missing edges as gaps in the result — the
//! join never fabricates a relation to complete the chain, and it
//! claims no causation (design §5 preamble).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::c8_fingerprint::{CandidateChange, EdgeLabel, InvestigationEdge};

/// Version of the C8-E provenance-join record shapes
/// (additive-only changes, as in the design §2 envelope rule).
pub const C8_PROVENANCE_SCHEMA_VERSION: u32 = 1;

/// Confidence of a PR → issue edge derived from a bare mention
/// (no link keyword): the mention is real evidence the two are
/// related, but it does not state that the PR addresses the
/// issue, so the edge is inferred and carries this confidence.
pub const MENTION_CONFIDENCE: f32 = 0.6;

/// Canonical ID of a commit record: `commit:<repo>@<sha>`.
pub fn commit_id(repo: &str, sha: &str) -> String {
    format!("commit:{repo}@{sha}")
}

/// Canonical ID of a pull-request record:
/// `pull_request:<repo>#<number>`.
pub fn pull_request_id(repo: &str, number: u64) -> String {
    format!("pull_request:{repo}#{number}")
}

/// Canonical ID of an issue record: `issue:<repo>#<number>`.
pub fn issue_id(repo: &str, number: u64) -> String {
    format!("issue:{repo}#{number}")
}

/// Canonical ID of a queue task: `queue_task:<id>`.
pub fn queue_task_id(task_id: &str) -> String {
    format!("queue_task:{task_id}")
}

/// Canonical ID of a session: `session:<id>`.
pub fn session_id(id: &str) -> String {
    format!("session:{id}")
}

/// A commit, as a gatherer read it from the source system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecord {
    /// Owning repository, `owner/name`.
    pub repo: String,
    /// Full commit SHA.
    pub sha: String,
}

/// A pull request, as a gatherer read it from the source system
/// (GitHub's PR record and its commit list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestRecord {
    /// Owning repository, `owner/name`.
    pub repo: String,
    pub number: u64,
    /// PR title, as recorded.
    pub title: String,
    /// PR body, as recorded; issue references are extracted from
    /// title and body by the join (§3's explicit-link extraction).
    pub body: String,
    /// SHAs the source lists as this PR's commits.
    pub commit_shas: Vec<String>,
    /// The merge commit the source records for this PR, when it
    /// has merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_commit_sha: Option<String>,
}

/// A queue task's provenance, as a gatherer read it from the
/// fleet queue's records (#9073–#9075 fields and queue history).
/// Every field beyond the task ID is optional in the source;
/// absence is meaningful and is preserved as unavailability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueTaskRecord {
    /// Queue task ID, in the queue's own numbering.
    pub task_id: String,
    /// Issue the task's payload names, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<(String, u64)>,
    /// Pull request the task's payload names, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<(String, u64)>,
    /// Session that claimed the task, when the queue history
    /// records one (#9075).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// The result of a provenance join: the evidenced edges, in a
/// deterministic order, with the gap lines the missing edges and
/// unavailable fields contribute (the same lines the edges
/// themselves report, collected for the bundle's gap list).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProvenanceJoin {
    pub edges: Vec<InvestigationEdge>,
    pub gaps: Vec<String>,
}

impl ProvenanceJoin {
    /// The candidate change this join associates with the commit,
    /// when at least one commit → PR → issue chain completes
    /// (design §5 step 6). The candidate's label is the weakest
    /// hop on the best chain: a chain with an inferred hop yields
    /// an inferred candidate carrying that hop's confidence and
    /// source. No completed chain, no candidate — association is
    /// never claimed from a partial chain.
    pub fn candidate_change(&self, commit: &CommitRecord) -> Option<CandidateChange> {
        let from = commit_id(&commit.repo, &commit.sha);
        let mut best: Option<(bool, f32, Option<String>, String)> = None;
        for hop1 in self
            .edges
            .iter()
            .filter(|e| e.kind == "commit_to_pull_request" && e.from_id == from && !e.is_gap())
        {
            let pr = hop1.to_id.as_ref()?;
            for hop2 in self
                .edges
                .iter()
                .filter(|e| e.kind == "pull_request_to_issue" && &e.from_id == pr && !e.is_gap())
            {
                let exact = hop1.label == EdgeLabel::Exact && hop2.label == EdgeLabel::Exact;
                let confidence = [hop1.confidence, hop2.confidence]
                    .into_iter()
                    .flatten()
                    .fold(1.0f32, f32::min);
                let source = hop2.source.clone().or_else(|| hop1.source.clone());
                let summary = format!("via {pr} -> {}", hop2.to_id.as_deref().unwrap_or(""));
                let better = match &best {
                    None => true,
                    Some((best_exact, best_conf, _, _)) => {
                        (exact, confidence) > (*best_exact, *best_conf)
                    }
                };
                if better {
                    best = Some((exact, confidence, source, summary));
                }
            }
        }
        best.map(|(exact, confidence, source, summary)| {
            if exact {
                CandidateChange::exact(commit_id(&commit.repo, &commit.sha), summary)
            } else {
                CandidateChange::inferred(
                    commit_id(&commit.repo, &commit.sha),
                    summary,
                    confidence,
                    source.unwrap_or_else(|| "provenance join".to_string()),
                )
            }
        })
    }
}

/// Keywords that make an issue reference in a PR title/body an
/// explicit link (§3): the PR states it addresses the issue.
const LINK_KEYWORDS: &[&str] = &[
    "close",
    "closes",
    "closed",
    "fix",
    "fixes",
    "fixed",
    "resolve",
    "resolves",
    "resolved",
    "ref",
    "refs",
    "references",
    "implements",
];

/// One issue reference extracted from PR text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IssueRef {
    repo: String,
    number: u64,
    linked: bool,
}

/// Extract issue references from a PR's title and body: `#123`
/// (the PR's own repo) and `owner/repo#123` (cross-repo). A
/// reference is `linked` when a link keyword directly precedes
/// it (within the same short clause); otherwise it is a bare
/// mention. Deterministic; duplicates collapse, linked wins over
/// mentioned for the same target.
fn extract_issue_refs(pr: &PullRequestRecord) -> Vec<IssueRef> {
    let text = format!("{}\n{}", pr.title, pr.body);
    let bytes = text.as_bytes();
    let mut refs: Vec<IssueRef> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'#' {
            i += 1;
            continue;
        }
        // Digits directly after '#'.
        let mut j = i + 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == i + 1 {
            i += 1;
            continue;
        }
        let number: u64 = text[i + 1..j].parse().unwrap_or(0);
        // Repo: `owner/repo` directly before '#', else the PR's repo.
        let mut repo = pr.repo.clone();
        if i >= 3 {
            let before = &text[..i];
            let tail_start = before
                .char_indices()
                .rev()
                .find(|(_, c)| {
                    !(c.is_alphanumeric() || *c == '/' || *c == '-' || *c == '_' || *c == '.')
                })
                .map(|(idx, c)| idx + c.len_utf8())
                .unwrap_or(0);
            let tail = &before[tail_start..];
            if tail.matches('/').count() == 1 && !tail.starts_with('/') {
                repo = tail.to_string();
            }
        }
        // Link keyword directly before the reference (skipping
        // the repo part and whitespace/punctuation).
        let clause_start = text[..i]
            .rfind(|c: char| c == '\n' || c == '.' || c == ';' || c == ',')
            .map(|p| p + 1)
            .unwrap_or(0);
        let clause = text[clause_start..i].to_lowercase();
        let linked = clause
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .any(|w| LINK_KEYWORDS.contains(&w));
        if number > 0 {
            match refs
                .iter_mut()
                .find(|r| r.repo == repo && r.number == number)
            {
                Some(existing) => existing.linked = existing.linked || linked,
                None => refs.push(IssueRef {
                    repo,
                    number,
                    linked,
                }),
            }
        }
        i = j;
    }
    refs
}

/// An exact edge with its provenance source recorded. (The core's
/// `InvestigationEdge::exact` leaves `source` unset; a join edge
/// always names the interface that stated the relation, per
/// #16674's per-edge source requirement. Confidence stays `None`:
/// exact edges never carry one.)
fn exact_edge(kind: &str, from_id: String, to_id: String, source: &str) -> InvestigationEdge {
    InvestigationEdge {
        kind: kind.to_string(),
        from_id,
        to_id: Some(to_id),
        label: EdgeLabel::Exact,
        confidence: None,
        source: Some(source.to_string()),
    }
}

/// Join one commit's provenance (design §5 step 4): commit → PR →
/// issue edges plus queue context, over records a gatherer read
/// from the live interfaces.
///
/// `authorized_repos` is the caller's authorized scope by owning
/// repository; `None` states no restriction (the gathered records
/// are the scope). A target in a repo outside the scope
/// terminates its chain silently — no edge, no gap.
pub fn join_commit_provenance(
    commit: &CommitRecord,
    pull_requests: &[PullRequestRecord],
    queue_tasks: &[QueueTaskRecord],
    authorized_repos: Option<&BTreeSet<String>>,
) -> ProvenanceJoin {
    let in_scope = |repo: &str| authorized_repos.is_none_or(|set| set.contains(repo));
    let from = commit_id(&commit.repo, &commit.sha);
    let mut edges: Vec<InvestigationEdge> = Vec::new();

    // Hop 1: commit -> PR, exact when the source states it.
    let mut matched: Vec<&PullRequestRecord> = Vec::new();
    for pr in pull_requests.iter().filter(|pr| pr.repo == commit.repo) {
        let (contains, is_merge) = (
            pr.commit_shas.iter().any(|s| s == &commit.sha),
            pr.merge_commit_sha.as_deref() == Some(commit.sha.as_str()),
        );
        if !contains && !is_merge {
            continue;
        }
        let source = if contains {
            "github: pull request commits"
        } else {
            "github: merge commit"
        };
        edges.push(exact_edge(
            "commit_to_pull_request",
            from.clone(),
            pull_request_id(&pr.repo, pr.number),
            source,
        ));
        matched.push(pr);
    }
    if matched.is_empty() {
        edges.push(InvestigationEdge::missing(
            "commit_to_pull_request",
            from.clone(),
        ));
    }

    // Hop 2: PR -> issue, from the PR's own text.
    let mut reached_issues: Vec<(String, u64)> = Vec::new();
    for pr in &matched {
        let pr_from = pull_request_id(&pr.repo, pr.number);
        let refs = extract_issue_refs(pr);
        let mut emitted = false;
        for r in &refs {
            if !in_scope(&r.repo) {
                // Unauthorized target: terminate silently.
                continue;
            }
            let to = issue_id(&r.repo, r.number);
            if r.linked {
                edges.push(exact_edge(
                    "pull_request_to_issue",
                    pr_from.clone(),
                    to,
                    "github: pull request link",
                ));
            } else {
                edges.push(InvestigationEdge::inferred(
                    "pull_request_to_issue",
                    pr_from.clone(),
                    to,
                    MENTION_CONFIDENCE,
                    "github: pull request mention",
                ));
            }
            reached_issues.push((r.repo.clone(), r.number));
            emitted = true;
        }
        if !emitted && refs.iter().all(|r| in_scope(&r.repo)) {
            edges.push(InvestigationEdge::missing("pull_request_to_issue", pr_from));
        }
    }

    // Queue context: tasks naming a reached issue or a matched
    // PR, and the sessions their claims recorded (#9075).
    for task in queue_tasks {
        let task_from = queue_task_id(&task.task_id);
        let mut context = false;
        if let Some((repo, number)) = &task.issue {
            if reached_issues.iter().any(|(r, n)| r == repo && n == number) {
                edges.push(exact_edge(
                    "issue_to_queue_task",
                    issue_id(repo, *number),
                    task_from.clone(),
                    "fleet-queue: task payload",
                ));
                context = true;
            }
        }
        if let Some((repo, number)) = &task.pull_request {
            if matched
                .iter()
                .any(|pr| &pr.repo == repo && pr.number == *number)
            {
                edges.push(exact_edge(
                    "pull_request_to_queue_task",
                    pull_request_id(repo, *number),
                    task_from.clone(),
                    "fleet-queue: task payload",
                ));
                context = true;
            }
        }
        if context {
            match &task.session_id {
                Some(session) => edges.push(exact_edge(
                    "queue_task_to_session",
                    task_from.clone(),
                    session_id(session),
                    "fleet-queue: claim record",
                )),
                None => edges.push(InvestigationEdge::missing(
                    "queue_task_to_session",
                    task_from.clone(),
                )),
            }
        }
    }

    // Deterministic order; re-joining the same records is
    // idempotent (§3: re-resolution is idempotent).
    edges.sort_by(|a, b| (&a.kind, &a.from_id, &a.to_id).cmp(&(&b.kind, &b.from_id, &b.to_id)));
    edges.dedup();
    let gaps = edges.iter().filter_map(|e| e.gap_description()).collect();
    ProvenanceJoin { edges, gaps }
}
