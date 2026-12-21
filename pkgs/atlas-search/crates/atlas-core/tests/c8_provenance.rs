//! C8-E provenance-join tests (developing-today/code#9576,
//! follow-on #16674).
//!
//! Oracle: the merged C8 design,
//! `doc/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation`,
//! §3 (link model: explicit links are extracted first; inferred
//! links always carry confidence and provenance; re-resolution
//! is idempotent; unauthorized targets terminate traversal
//! without exposing their existence) and §5 step 4 (build only
//! evidenced relations — commit → PR → issue plus
//! worktree/session/queue-attempt context from #9073–#9075 and
//! queue history when present; each edge records its source and
//! confidence; missing edges remain missing) and §6 (absent
//! fields are unavailable, never inferred; an excluded target is
//! not represented by a placeholder or count).
//!
//! This is the live-interface slices' share of the design's
//! investigation model test (verification contract): a fixture
//! event graph with explicit and inferred edges, missing
//! commit/PR/issue links, and an unauthorized target. The join
//! is pure over gathered records, so the fixture stands in for
//! the live interfaces exactly as a gatherer's reads would
//! arrive.

use std::collections::BTreeSet;

use atlas_core::c8_fingerprint::EdgeLabel;
use atlas_core::c8_provenance::{
    CommitRecord, PullRequestRecord, QueueTaskRecord, join_commit_provenance,
};

const SHA: &str = "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111";

fn commit() -> CommitRecord {
    CommitRecord {
        repo: "developing-today/code".to_string(),
        sha: SHA.to_string(),
    }
}

fn pr(number: u64, body: &str, commits: &[&str]) -> PullRequestRecord {
    PullRequestRecord {
        repo: "developing-today/code".to_string(),
        number,
        title: format!("PR {number}"),
        body: body.to_string(),
        commit_shas: commits.iter().map(|s| s.to_string()).collect(),
        merge_commit_sha: None,
    }
}

fn edge(join: &atlas_core::c8_provenance::ProvenanceJoin, kind: &str) -> Vec<String> {
    join.edges
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| {
            format!(
                "{} -> {} [{}]",
                e.from_id,
                e.to_id.as_deref().unwrap_or("<gap>"),
                e.label.as_str()
            )
        })
        .collect()
}

#[test]
fn explicit_chain_is_exact_and_completes_a_candidate() {
    let join = join_commit_provenance(&commit(), &[pr(501, "Closes #777", &[SHA])], &[], None);
    assert_eq!(
        edge(&join, "commit_to_pull_request"),
        [
            "commit:developing-today/code@aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111 -> pull_request:developing-today/code#501 [exact]"
        ]
    );
    assert_eq!(
        edge(&join, "pull_request_to_issue"),
        ["pull_request:developing-today/code#501 -> issue:developing-today/code#777 [exact]"]
    );
    assert!(join.gaps.is_empty(), "gaps: {:?}", join.gaps);
    let hop = join
        .edges
        .iter()
        .find(|e| e.kind == "commit_to_pull_request")
        .expect("hop 1");
    assert_eq!(hop.source.as_deref(), Some("github: pull request commits"));
    assert_eq!(hop.confidence, None, "exact edges never carry confidence");
    let candidate = join.candidate_change(&commit()).expect("completed chain");
    assert_eq!(candidate.label, EdgeLabel::Exact);
    assert_eq!(candidate.confidence, None);
}

#[test]
fn merge_commit_match_links_commit_to_pr() {
    let mut merged = pr(502, "Refs #778", &[]);
    merged.merge_commit_sha = Some(SHA.to_string());
    let join = join_commit_provenance(&commit(), &[merged], &[], None);
    let hop = join
        .edges
        .iter()
        .find(|e| e.kind == "commit_to_pull_request")
        .expect("hop 1");
    assert_eq!(hop.source.as_deref(), Some("github: merge commit"));
    assert!(join.candidate_change(&commit()).is_some());
}

#[test]
fn mention_only_hop_is_inferred_and_downgrades_the_candidate() {
    let join = join_commit_provenance(
        &commit(),
        &[pr(
            503,
            "This came up while looking at #779 last week.",
            &[SHA],
        )],
        &[],
        None,
    );
    let hop2 = join
        .edges
        .iter()
        .find(|e| e.kind == "pull_request_to_issue")
        .expect("hop 2");
    assert_eq!(hop2.label, EdgeLabel::Inferred);
    assert_eq!(
        hop2.confidence,
        Some(atlas_core::c8_provenance::MENTION_CONFIDENCE)
    );
    assert_eq!(hop2.source.as_deref(), Some("github: pull request mention"));
    let candidate = join.candidate_change(&commit()).expect("completed chain");
    assert_eq!(candidate.label, EdgeLabel::Inferred);
    assert_eq!(
        candidate.confidence,
        Some(atlas_core::c8_provenance::MENTION_CONFIDENCE)
    );
    assert!(
        candidate.source.is_some(),
        "inferred candidates carry provenance"
    );
}

#[test]
fn missing_pull_request_is_a_preserved_gap() {
    let join = join_commit_provenance(&commit(), &[pr(504, "Closes #780", &["bbbb"])], &[], None);
    assert_eq!(
        edge(&join, "commit_to_pull_request"),
        ["commit:developing-today/code@aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111 -> <gap> [exact]"]
    );
    assert_eq!(
        join.gaps,
        [
            "missing link: commit_to_pull_request from commit:developing-today/code@aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111"
        ]
    );
    assert!(join.candidate_change(&commit()).is_none());
}

#[test]
fn missing_issue_link_is_a_preserved_gap() {
    let join = join_commit_provenance(
        &commit(),
        &[pr(505, "No issue reference.", &[SHA])],
        &[],
        None,
    );
    assert_eq!(
        join.gaps,
        ["missing link: pull_request_to_issue from pull_request:developing-today/code#505"]
    );
    assert!(join.candidate_change(&commit()).is_none());
}

#[test]
fn unauthorized_cross_repo_target_terminates_silently() {
    let scope: BTreeSet<String> = ["developing-today/code".to_string()].into_iter().collect();
    let join = join_commit_provenance(
        &commit(),
        &[pr(506, "Closes secret-org/secret-repo#42", &[SHA])],
        &[],
        Some(&scope),
    );
    // No edge to the unauthorized target, and no gap naming or
    // counting it (design §3/§6).
    assert!(
        join.edges
            .iter()
            .all(|e| e.to_id.as_deref() != Some("issue:secret-org/secret-repo#42"))
    );
    assert!(join.gaps.iter().all(|g| !g.contains("secret")));
    assert!(join.candidate_change(&commit()).is_none());
}

#[test]
fn queue_context_edges_and_absent_session_is_unavailable() {
    let tasks = vec![
        QueueTaskRecord {
            task_id: "23770".to_string(),
            issue: Some(("developing-today/code".to_string(), 777)),
            pull_request: None,
            session_id: Some("ses_abc".to_string()),
        },
        QueueTaskRecord {
            task_id: "23771".to_string(),
            issue: None,
            pull_request: Some(("developing-today/code".to_string(), 501)),
            session_id: None,
        },
    ];
    let join = join_commit_provenance(&commit(), &[pr(501, "Closes #777", &[SHA])], &tasks, None);
    assert_eq!(
        edge(&join, "issue_to_queue_task"),
        ["issue:developing-today/code#777 -> queue_task:23770 [exact]"]
    );
    assert_eq!(
        edge(&join, "queue_task_to_session"),
        [
            "queue_task:23770 -> session:ses_abc [exact]",
            "queue_task:23771 -> <gap> [exact]",
        ]
    );
    assert!(
        join.gaps
            .contains(&"missing link: queue_task_to_session from queue_task:23771".to_string())
    );
}

#[test]
fn join_is_deterministic_and_idempotent() {
    let records = vec![
        pr(501, "Closes #777", &[SHA]),
        pr(501, "Closes #777", &[SHA]),
    ];
    let first = join_commit_provenance(&commit(), &records, &[], None);
    let second = join_commit_provenance(&commit(), &records, &[], None);
    assert_eq!(first, second, "same gathered records, same join");
    assert_eq!(
        first.edges.len(),
        2,
        "duplicate gathered records do not duplicate edges"
    );
}
