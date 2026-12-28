//! Atlas GitHub objects leg (#18761): slice E3 of the continuous-ingestion
//! design (`doc/2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/`,
//! §3 table row "GitHub", §8 slice E3), built beside the #6023 comments
//! feed in [`crate::github_comments`].
//!
//! The leg covers the rest of #9097 item 2: issue and PR descriptions,
//! default-branch commits and default-branch files, for the four in-scope
//! owners of the sources inventory (`doc/atlas-sources-inventory.md` §2).
//! Its candidates run through the #6019 sweep runner as class `code-repo`.
//!
//! What this module owns, as pure functions over parsed API rows:
//!
//! - Per-repo cursors ([`RepoCursor`]): `updated_at` for issues and for
//!   PRs (separately), the last ingested default-branch commit, and the
//!   default-branch tree id with a completeness flag. The #6023 comment
//!   watermark is never reused for these.
//! - Delta selection: only objects newer than the stored cursor.
//! - Candidate facts for the sweep filter: closed issues and PRs,
//!   default-branch commits and files of a committed tree are final;
//!   open issues and PRs are held (`Hold(None)`). Secret-pattern text is
//!   `secret-tier-held`, oversize files are rejected unread, files whose
//!   blob was already landed are duplicate-content rejects, and binary
//!   files carry no searchable text (`no-question`).
//! - A [`LegPlan`] that becomes the `run-once` request, and the cursor
//!   commit that advances a repo's cursor only once the sweep state holds
//!   that repo's manifest records for the batch (#6019 §6).
//!
//! The network half (gh API calls, sequential and resumable per repo,
//! HTTP 451 skip-and-log) lives in `bin/atlas-github-objects.rs`. Nothing
//! here schedules anything; recurring runs stay gated on #7969. The
//! external repository set is never accepted (gated on #6024 and #6052):
//! [`in_estate`] admits only the four owners.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::classify::detect_secret_patterns;
use crate::error::{Error, Result};
use crate::sweep::{
    CandidateFacts, EnvelopeLine, Measurements, OVERSIZE_BYTES, RunRequest, SourceClass, SweepState,
};

/// The sweep class this leg feeds (design §3: GitHub → `code-repo`).
pub const CLASS: SourceClass = SourceClass::CodeRepo;

/// The in-scope owners (sources inventory §2). The external set is not
/// listed here and stays out until #6024 and #6052 clear.
pub const ESTATE_OWNERS: [&str; 4] = [
    "developing-today",
    "developing-today-forks",
    "Clustered-Computing",
    "dezren39",
];

/// Prefix of a file candidate's content address. A git blob id names its
/// content exactly, so an unchanged file in a changed tree is recognised as
/// landed without fetching it again.
pub const BLOB_ADDRESS_PREFIX: &str = "git-blob:";

/// Whether `repo` is an `owner/name` pair owned by the in-scope estate.
#[must_use]
pub fn in_estate(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    ESTATE_OWNERS.iter().any(|o| o.eq_ignore_ascii_case(owner))
        && !name.is_empty()
        && !matches!(name, "." | "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Why a repository was skipped and logged instead of stopping the run.
/// Any other API failure stops the run with its partial plan saved.
#[must_use]
pub fn skip_reason(error: &str) -> Option<&'static str> {
    if error.contains("Repository access blocked") || error.contains("HTTP 451") {
        Some("access-blocked")
    } else if error.contains("Git Repository is empty") {
        Some("empty-repository")
    } else {
        None
    }
}

/// One repository's cursors. Every field is independent: issue bodies and
/// PR bodies each keep their own `updated_at`, commits keep the newest
/// ingested default-branch commit, and files keep the tree they last
/// walked. `tree_complete` is false when that tree's listing was truncated,
/// so the next run walks it again rather than treating it as seen.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct RepoCursor {
    pub issues_updated_at: Option<String>,
    pub pulls_updated_at: Option<String>,
    pub commit_head: Option<String>,
    pub tree_id: Option<String>,
    pub tree_complete: bool,
}

impl RepoCursor {
    /// The earliest `updated_at` the issues stream must be read from, or
    /// `None` when either half has never run (read everything).
    #[must_use]
    pub fn issues_since(&self) -> Option<&str> {
        match (&self.issues_updated_at, &self.pulls_updated_at) {
            (Some(a), Some(b)) => Some(if a <= b { a } else { b }),
            _ => None,
        }
    }

    /// Whether the default-branch tree `tree_id` still needs walking.
    #[must_use]
    pub fn tree_needs_walk(&self, tree_id: &str) -> bool {
        self.tree_id.as_deref() != Some(tree_id) || !self.tree_complete
    }
}

/// The cursor file: one [`RepoCursor`] per repository, plus the repos the
/// last committed run skipped and why.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ObjectCursors {
    pub repos: BTreeMap<String, RepoCursor>,
    pub skipped: BTreeMap<String, String>,
}

impl ObjectCursors {
    /// Load the cursor file. An absent file is a fresh estate; a malformed
    /// one is an error (it is never silently reset, because a reset would
    /// re-read the whole estate).
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::backend(format!("read {}: {e}", path.display())))?;
        serde_json::from_str(&text)
            .map_err(|e| Error::backend(format!("parse {}: {e}", path.display())))
    }

    /// Persist through a temporary file and a rename.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_json_atomically(path, self)
    }

    #[must_use]
    pub fn cursor(&self, repo: &str) -> RepoCursor {
        self.repos.get(repo).cloned().unwrap_or_default()
    }
}

pub(crate) fn write_json_atomically<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::backend(format!("create {}: {e}", parent.display())))?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| Error::backend(format!("serialize {}: {e}", path.display())))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| Error::backend(format!("rename to {}: {e}", path.display())))
}

fn str_field<'a>(row: &'a Json, field: &str, what: &str) -> Result<&'a str> {
    row.get(field)
        .and_then(Json::as_str)
        .ok_or_else(|| Error::backend(format!("{what}: missing string field {field:?}")))
}

fn opt_str(row: &Json, pointer: &str) -> String {
    row.pointer(pointer)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Both GitHub writers use the exact login provided by the API. Keep
/// managed-user underscores and app suffixes verbatim. A deleted user's
/// shared ghost account cannot identify the original author.
pub(crate) fn author_labels(login: &str) -> BTreeMap<String, Vec<String>> {
    let name = login.strip_suffix("[bot]").unwrap_or(login);
    if name.is_empty()
        || name.len() > 39
        || login.eq_ignore_ascii_case("ghost")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name.as_bytes()[name.len() - 1].is_ascii_alphanumeric()
    {
        return BTreeMap::new();
    }
    BTreeMap::from([(
        crate::launchpad::OWNER_DIMENSION.to_owned(),
        vec![login.to_owned()],
    )])
}

/// An issue or PR as the issues endpoint returns it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssueObject {
    pub number: u64,
    pub pull_request: bool,
    pub open: bool,
    pub title: String,
    pub body: String,
    pub author: String,
    pub updated_at: String,
}

/// Parse one row of `repos/{repo}/issues?state=all`.
pub fn parse_issue(row: &Json) -> Result<IssueObject> {
    let number = row
        .get("number")
        .and_then(Json::as_u64)
        .ok_or_else(|| Error::backend("issue row: missing number"))?;
    let state = str_field(row, "state", "issue row")?;
    if !matches!(state, "open" | "closed") {
        return Err(Error::backend(format!(
            "issue row: unknown state {state:?}"
        )));
    }
    Ok(IssueObject {
        number,
        pull_request: row.get("pull_request").is_some_and(|v| !v.is_null()),
        open: state == "open",
        title: opt_str(row, "/title"),
        body: opt_str(row, "/body"),
        author: opt_str(row, "/user/login"),
        updated_at: str_field(row, "updated_at", "issue row")?.to_string(),
    })
}

/// A default-branch commit as the commits endpoint returns it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitObject {
    pub sha: String,
    pub message: String,
    /// Git display name retained in the indexed text and content address.
    pub author: String,
    /// Linked GitHub account, empty when GitHub supplies no attribution.
    pub author_login: String,
    pub date: String,
}

/// Parse one row of `repos/{repo}/commits?sha={branch}`.
pub fn parse_commit(row: &Json) -> Result<CommitObject> {
    Ok(CommitObject {
        sha: str_field(row, "sha", "commit row")?.to_string(),
        message: opt_str(row, "/commit/message"),
        author: opt_str(row, "/commit/author/name"),
        author_login: opt_str(row, "/author/login"),
        date: opt_str(row, "/commit/author/date"),
    })
}

/// One file of a default-branch tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeBlob {
    pub path: String,
    pub sha: String,
    pub size: u64,
}

/// A recursive default-branch tree listing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeListing {
    pub sha: String,
    pub truncated: bool,
    pub blobs: Vec<TreeBlob>,
}

/// Parse `repos/{repo}/git/trees/{sha}?recursive=1`. Only regular files
/// are kept: symlinks (mode 120000) name a path rather than content, and
/// submodules (type `commit`) belong to another repository.
pub fn parse_tree(value: &Json) -> Result<TreeListing> {
    let sha = str_field(value, "sha", "tree")?.to_string();
    let truncated = value
        .get("truncated")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let entries = value
        .get("tree")
        .and_then(Json::as_array)
        .ok_or_else(|| Error::backend("tree: missing tree array"))?;
    let mut blobs = Vec::new();
    for entry in entries {
        if entry.get("type").and_then(Json::as_str) != Some("blob")
            || entry.get("mode").and_then(Json::as_str) == Some("120000")
        {
            continue;
        }
        blobs.push(TreeBlob {
            path: str_field(entry, "path", "tree entry")?.to_string(),
            sha: str_field(entry, "sha", "tree entry")?.to_string(),
            size: entry.get("size").and_then(Json::as_u64).unwrap_or(0),
        });
    }
    blobs.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(TreeListing {
        sha,
        truncated,
        blobs,
    })
}

/// Issues and PRs newer than their own cursor half. A held (open) object
/// is still selected: the sweep records it as held, and when it closes its
/// `updated_at` moves past the cursor, so it is offered again.
#[must_use]
pub fn select_issue_delta<'a>(
    cursor: &RepoCursor,
    rows: &'a [IssueObject],
) -> Vec<&'a IssueObject> {
    rows.iter()
        .filter(|row| {
            let mark = if row.pull_request {
                &cursor.pulls_updated_at
            } else {
                &cursor.issues_updated_at
            };
            mark.as_deref().is_none_or(|m| row.updated_at.as_str() > m)
        })
        .collect()
}

/// Default-branch commits newer than the cursor head, given the history
/// newest first. When the head is not in `rows` (first run, or history
/// rewritten past it) every supplied commit is new; the caller pages
/// until it finds the head or exhausts the history.
#[must_use]
pub fn select_commit_delta<'a>(
    cursor: &RepoCursor,
    rows: &'a [CommitObject],
) -> Vec<&'a CommitObject> {
    rows.iter()
        .take_while(|row| cursor.commit_head.as_deref() != Some(row.sha.as_str()))
        .collect()
}

/// The text of an issue or PR document. `updated_at` is left out on
/// purpose: a comment bumps it without changing the body, and an
/// unchanged body must hash to the same address (a duplicate reject).
#[must_use]
pub fn issue_text(repo: &str, issue: &IssueObject) -> String {
    let kind = if issue.pull_request {
        "pull request"
    } else {
        "issue"
    };
    format!(
        "{kind} {repo}#{}: {}\nauthor: {}\n\n{}",
        issue.number, issue.title, issue.author, issue.body
    )
}

/// The text of a commit document: the message and its attribution. The
/// changed content itself arrives through the files of the next tree.
#[must_use]
pub fn commit_text(repo: &str, commit: &CommitObject) -> String {
    format!(
        "commit {repo}@{}\nauthor: {}\ndate: {}\n\n{}",
        commit.sha, commit.author, commit.date, commit.message
    )
}

#[must_use]
pub fn issue_ref(repo: &str, issue: &IssueObject) -> String {
    let segment = if issue.pull_request { "pull" } else { "issues" };
    format!("github:{repo}/{segment}/{}", issue.number)
}

#[must_use]
pub fn commit_ref(repo: &str, sha: &str) -> String {
    format!("github:{repo}/commit/{sha}")
}

#[must_use]
pub fn file_ref(repo: &str, tree: &str, path: &str) -> String {
    format!("github:{repo}/blob/{tree}/{path}")
}

#[must_use]
pub fn blob_address(sha: &str) -> String {
    format!("{BLOB_ADDRESS_PREFIX}{sha}")
}

fn text_facts(source_ref: String, text: &str, terminal: bool) -> CandidateFacts {
    CandidateFacts {
        source_ref,
        bytes: text.len() as u64,
        content_address: Some(blake3::hash(text.as_bytes()).to_hex().to_string()),
        secret_tier: !detect_secret_patterns(text).is_empty(),
        terminal,
        has_substance: !text.trim().is_empty(),
        ..CandidateFacts::default()
    }
}

// Keep labels beside the exact source and address across plan resume
// and request serialization. Only the sweep's accepted-item callback
// may consume them, after checking the actual landed set.
fn with_author(mut facts: CandidateFacts, login: &str) -> CandidateFacts {
    use crate::sweep::{FilterOutcome, filter_candidate};
    if filter_candidate(CLASS, &facts, &HashSet::new()) == FilterOutcome::Accept {
        facts.generic_labels = author_labels(login);
    }
    facts
}

/// Sweep facts for an issue or PR: final once closed, held while open.
#[must_use]
pub fn issue_facts(repo: &str, issue: &IssueObject) -> CandidateFacts {
    let facts = text_facts(
        issue_ref(repo, issue),
        &issue_text(repo, issue),
        !issue.open,
    );
    with_author(facts, &issue.author)
}

/// Sweep facts for a default-branch commit (always final).
#[must_use]
pub fn commit_facts(repo: &str, commit: &CommitObject) -> CandidateFacts {
    let mut facts = text_facts(
        commit_ref(repo, &commit.sha),
        &commit_text(repo, commit),
        true,
    );
    facts.has_substance = !commit.message.trim().is_empty();
    with_author(facts, &commit.author_login)
}

/// What the fetcher learned about one file's content.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FileContent {
    /// UTF-8 text, read in full.
    Text(String),
    /// Not UTF-8: no searchable text.
    Binary,
    /// Deliberately not fetched: oversize, or the blob is already landed.
    NotRead,
}

/// Whether the fetcher must read a blob: never when it is oversize (never
/// partially read, #6019 §4) or already landed (the address alone decides
/// the duplicate reject).
#[must_use]
pub fn blob_needs_read(blob: &TreeBlob, landed: &HashSet<String>) -> bool {
    blob.size <= OVERSIZE_BYTES && !landed.contains(&blob_address(&blob.sha))
}

/// Sweep facts for a default-branch file. Files of a committed tree are
/// final. Oversize files carry no address and are rejected unread; landed
/// blobs are duplicate rejects; binary files have no substance.
#[must_use]
pub fn file_facts(
    repo: &str,
    tree: &str,
    blob: &TreeBlob,
    content: &FileContent,
) -> CandidateFacts {
    let mut facts = CandidateFacts {
        source_ref: file_ref(repo, tree, &blob.path),
        bytes: blob.size,
        terminal: true,
        ..CandidateFacts::default()
    };
    if blob.size > OVERSIZE_BYTES {
        return facts;
    }
    facts.content_address = Some(blob_address(&blob.sha));
    match content {
        FileContent::Text(text) => {
            facts.bytes = text.len() as u64;
            facts.secret_tier = !detect_secret_patterns(text).is_empty();
            facts.has_substance = !text.trim().is_empty();
        }
        FileContent::Binary => {}
        // Already landed: the duplicate check rejects it before the
        // substance question is asked.
        FileContent::NotRead => facts.has_substance = true,
    }
    facts
}

/// Per-repo object counts selected this run (for the plan and the log).
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct RepoCounts {
    pub issues: u64,
    pub pulls: u64,
    pub commits: u64,
    pub files: u64,
}

/// One repository's share of a batch: its candidates, the cursor they
/// were read from and the cursor to store once they are durable.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct RepoPlan {
    pub cursor_before: RepoCursor,
    pub proposed: RepoCursor,
    pub candidates: Vec<CandidateFacts>,
    pub counts: RepoCounts,
    /// The default-branch tree listing was truncated: its files are only
    /// part of the tree, and the proposed cursor keeps `tree_complete`
    /// false so the next run walks it again.
    pub tree_truncated: bool,
}

/// Everything one leg run selected, saved after each repository so an
/// interrupted run resumes at the next one.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LegPlan {
    pub run_id: String,
    pub batch_id: String,
    pub host: String,
    pub at: String,
    pub now_unix: u64,
    pub repos: BTreeMap<String, RepoPlan>,
    /// Repositories skipped and logged this run, with the reason.
    pub skipped: BTreeMap<String, String>,
}

impl LegPlan {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::backend(format!("read {}: {e}", path.display())))?;
        serde_json::from_str(&text)
            .map_err(|e| Error::backend(format!("parse {}: {e}", path.display())))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_json_atomically(path, self)
    }

    /// Every candidate of the batch, in repository order.
    pub fn candidates(&self) -> impl Iterator<Item = &CandidateFacts> {
        self.repos.values().flat_map(|plan| plan.candidates.iter())
    }

    /// Total bytes the batch would read, for the §4 projected-batch slot.
    #[must_use]
    pub fn projected_bytes(&self) -> u64 {
        self.candidates().map(|c| c.bytes).sum()
    }

    /// The `run-once` request for `atlas-sweep run-once`. Measurements
    /// and the plan envelope come from the caller (the host probe and the
    /// human-set plan); this builder invents neither.
    #[must_use]
    pub fn request(&self, measurements: Measurements, envelope: Vec<EnvelopeLine>) -> RunRequest {
        RunRequest {
            run_id: self.run_id.clone(),
            batch_id: self.batch_id.clone(),
            source_class: CLASS,
            host: self.host.clone(),
            at: self.at.clone(),
            now_unix: self.now_unix,
            candidates: self.candidates().cloned().collect(),
            item_failures: Vec::new(),
            measurements,
            envelope,
            embed_usd: 0.0,
            embedding_ledger_ref: None,
            embedding_ledger: None,
            embed_usd_median: None,
        }
    }
}

/// Whether the sweep state holds this repository's share of the batch.
/// Every candidate must have a manifest record under the batch id (or be
/// dead-lettered, which the runner records instead of re-offering). A
/// repository with no candidates is durable once the batch's report row
/// exists, so its cursor cannot move ahead of a run that never happened.
#[must_use]
pub fn repo_is_durable(state: &SweepState, batch_id: &str, plan: &RepoPlan) -> bool {
    if plan.candidates.is_empty() {
        return state
            .last_reports
            .iter()
            .any(|row| row.batch_id == batch_id);
    }
    let recorded: HashSet<&str> = state
        .manifest
        .iter()
        .filter(|record| record.batch_id == batch_id)
        .map(|record| record.source_ref.as_str())
        .collect();
    plan.candidates.iter().all(|c| {
        recorded.contains(c.source_ref.as_str()) || state.dead_letters.contains(&c.source_ref)
    })
}

/// What a cursor commit did.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommitOutcome {
    pub advanced: Vec<String>,
    pub pending: Vec<String>,
}

/// Advance each repository's cursor to its proposed value, but only for
/// repositories whose manifest records are durable in the sweep state.
/// The others keep their cursor, so the next run reads the same range
/// again; landed content then rejects as duplicate, and nothing new is
/// staged twice.
pub fn commit_cursors(
    cursors: &mut ObjectCursors,
    plan: &LegPlan,
    state: &SweepState,
) -> CommitOutcome {
    let mut outcome = CommitOutcome::default();
    for (repo, repo_plan) in &plan.repos {
        if repo_is_durable(state, &plan.batch_id, repo_plan) {
            cursors
                .repos
                .insert(repo.clone(), repo_plan.proposed.clone());
            cursors.skipped.remove(repo);
            outcome.advanced.push(repo.clone());
        } else {
            outcome.pending.push(repo.clone());
        }
    }
    for (repo, reason) in &plan.skipped {
        cursors.skipped.insert(repo.clone(), reason.clone());
    }
    outcome
}

/// Build one repository's plan from rows the fetcher already read.
/// `issues` is the issues stream since [`RepoCursor::issues_since`],
/// `commits` the default-branch history newest first, and `tree` the
/// default-branch tree with each file's content (or `None` when the tree
/// was not walked because the cursor already covers it).
#[must_use]
pub fn plan_repo(
    repo: &str,
    cursor: &RepoCursor,
    issues: &[IssueObject],
    commits: &[CommitObject],
    tree: Option<(&TreeListing, &[FileContent])>,
) -> RepoPlan {
    let mut plan = RepoPlan {
        cursor_before: cursor.clone(),
        proposed: cursor.clone(),
        ..RepoPlan::default()
    };
    for issue in select_issue_delta(cursor, issues) {
        plan.candidates.push(issue_facts(repo, issue));
        let mark = if issue.pull_request {
            plan.counts.pulls += 1;
            &mut plan.proposed.pulls_updated_at
        } else {
            plan.counts.issues += 1;
            &mut plan.proposed.issues_updated_at
        };
        if mark
            .as_deref()
            .is_none_or(|m| issue.updated_at.as_str() > m)
        {
            *mark = Some(issue.updated_at.clone());
        }
    }
    let new_commits = select_commit_delta(cursor, commits);
    for commit in &new_commits {
        plan.candidates.push(commit_facts(repo, commit));
        plan.counts.commits += 1;
    }
    // Pagination can repeat an object. Two observations of a commit
    // can share an address even when the linked login changed, since
    // the account link is separate from Git's immutable content.
    // Preserve the sweep decisions but never pick an owner by order.
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
    for facts in &plan.candidates {
        if !seen.insert(facts.source_ref.as_str()) {
            repeated.insert(facts.source_ref.clone());
        }
    }
    if !repeated.is_empty() {
        for facts in &mut plan.candidates {
            if repeated.contains(&facts.source_ref) {
                facts
                    .generic_labels
                    .remove(crate::launchpad::OWNER_DIMENSION);
            }
        }
    }
    if let Some(head) = commits.first() {
        plan.proposed.commit_head = Some(head.sha.clone());
    }
    if let Some((listing, contents)) = tree {
        for (blob, content) in listing.blobs.iter().zip(contents) {
            plan.candidates
                .push(file_facts(repo, &listing.sha, blob, content));
            plan.counts.files += 1;
        }
        plan.tree_truncated = listing.truncated;
        plan.proposed.tree_id = Some(listing.sha.clone());
        plan.proposed.tree_complete = !listing.truncated;
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sweep::{FilterOutcome, ManifestRecord, RunReportRow, filter_candidate};
    use serde_json::json;

    const REPO: &str = "developing-today/code";

    fn issue(number: u64, pr: bool, state: &str, updated: &str, body: &str) -> IssueObject {
        let mut row = json!({
            "number": number,
            "state": state,
            "title": format!("title {number}"),
            "body": body,
            "user": {"login": "someone"},
            "updated_at": updated,
        });
        if pr {
            row["pull_request"] = json!({"url": "x"});
        }
        parse_issue(&row).expect("issue row")
    }

    fn commit(sha: &str, message: &str) -> CommitObject {
        parse_commit(&json!({
            "sha": sha,
            "commit": {"message": message, "author": {"name": "a", "date": "2026-12-01T00:00:00Z"}},
        }))
        .expect("commit row")
    }

    fn tree(sha: &str, truncated: bool) -> TreeListing {
        parse_tree(&json!({
            "sha": sha,
            "truncated": truncated,
            "tree": [
                {"path": "b.md", "type": "blob", "mode": "100644", "sha": "bb", "size": 5},
                {"path": "a.rs", "type": "blob", "mode": "100644", "sha": "aa", "size": 3},
                {"path": "link", "type": "blob", "mode": "120000", "sha": "ll", "size": 4},
                {"path": "sub", "type": "commit", "mode": "160000", "sha": "cc"},
                {"path": "dir", "type": "tree", "mode": "040000", "sha": "dd"},
            ],
        }))
        .expect("tree")
    }

    fn outcome(facts: &CandidateFacts, landed: &HashSet<String>) -> FilterOutcome {
        filter_candidate(CLASS, facts, landed)
    }

    #[test]
    fn estate_admits_the_four_owners_and_nothing_external() {
        for repo in [
            "developing-today/code",
            "developing-today-forks/opencode",
            "Clustered-Computing/x",
            "clustered-computing/x",
            "dezren39/edsebooks",
        ] {
            assert!(in_estate(repo), "{repo}");
        }
        for repo in [
            "rust-lang/rust",
            "developing-today",
            "dezren39/",
            "dezren39/..",
            "a/b/c",
        ] {
            assert!(!in_estate(repo), "{repo}");
        }
    }

    #[test]
    fn skip_reasons_cover_blocked_and_empty_repos_only() {
        assert_eq!(
            skip_reason("gh: Repository access blocked (HTTP 451)"),
            Some("access-blocked")
        );
        assert_eq!(
            skip_reason("gh: Git Repository is empty. (HTTP 409)"),
            Some("empty-repository")
        );
        assert_eq!(skip_reason("gh: API rate limit exceeded (HTTP 403)"), None);
    }

    #[test]
    fn tree_parsing_keeps_regular_files_sorted() {
        let listing = tree("t1", false);
        let paths: Vec<_> = listing.blobs.iter().map(|b| b.path.as_str()).collect();
        assert_eq!(paths, ["a.rs", "b.md"]);
        assert!(!listing.truncated);
    }

    #[test]
    fn issue_and_pull_cursors_advance_independently() {
        let cursor = RepoCursor {
            issues_updated_at: Some("2026-12-02T00:00:00Z".into()),
            pulls_updated_at: Some("2026-12-01T00:00:00Z".into()),
            ..RepoCursor::default()
        };
        assert_eq!(cursor.issues_since(), Some("2026-12-01T00:00:00Z"));
        let rows = vec![
            issue(1, false, "closed", "2026-12-01T12:00:00Z", "old issue"),
            issue(2, true, "closed", "2026-12-01T12:00:00Z", "new pr"),
            issue(3, false, "closed", "2026-12-02T00:00:00Z", "at the mark"),
            issue(4, false, "closed", "2026-12-03T00:00:00Z", "new issue"),
        ];
        let numbers: Vec<_> = select_issue_delta(&cursor, &rows)
            .iter()
            .map(|i| i.number)
            .collect();
        assert_eq!(numbers, [2, 4]);
        let plan = plan_repo(REPO, &cursor, &rows, &[], None);
        assert_eq!(
            plan.proposed.issues_updated_at.as_deref(),
            Some("2026-12-03T00:00:00Z")
        );
        assert_eq!(
            plan.proposed.pulls_updated_at.as_deref(),
            Some("2026-12-01T12:00:00Z")
        );
        assert_eq!(
            plan.counts,
            RepoCounts {
                issues: 1,
                pulls: 1,
                ..RepoCounts::default()
            }
        );
        assert_eq!(RepoCursor::default().issues_since(), None);
    }

    #[test]
    fn commit_delta_stops_at_the_stored_head() {
        let rows = vec![
            commit("c3", "three"),
            commit("c2", "two"),
            commit("c1", "one"),
        ];
        let cursor = RepoCursor {
            commit_head: Some("c2".into()),
            ..RepoCursor::default()
        };
        let shas: Vec<_> = select_commit_delta(&cursor, &rows)
            .iter()
            .map(|c| c.sha.as_str())
            .collect();
        assert_eq!(shas, ["c3"]);
        assert_eq!(select_commit_delta(&RepoCursor::default(), &rows).len(), 3);
        let plan = plan_repo(REPO, &cursor, &[], &rows, None);
        assert_eq!(plan.proposed.commit_head.as_deref(), Some("c3"));
        assert_eq!(plan.counts.commits, 1);
        // No new history leaves the head where it was.
        let quiet = plan_repo(REPO, &cursor, &[], &[], None);
        assert_eq!(quiet.proposed.commit_head.as_deref(), Some("c2"));
    }

    #[test]
    fn tree_cursor_walks_changed_or_incomplete_trees_only() {
        let complete = RepoCursor {
            tree_id: Some("t1".into()),
            tree_complete: true,
            ..RepoCursor::default()
        };
        assert!(!complete.tree_needs_walk("t1"));
        assert!(complete.tree_needs_walk("t2"));
        let incomplete = RepoCursor {
            tree_complete: false,
            ..complete.clone()
        };
        assert!(incomplete.tree_needs_walk("t1"));

        let listing = tree("t2", true);
        let contents = [
            FileContent::Text("fn main() {}".into()),
            FileContent::Text("# doc".into()),
        ];
        let plan = plan_repo(REPO, &complete, &[], &[], Some((&listing, &contents)));
        assert!(plan.tree_truncated);
        assert_eq!(plan.proposed.tree_id.as_deref(), Some("t2"));
        assert!(
            !plan.proposed.tree_complete,
            "a truncated tree stays incomplete"
        );
        assert_eq!(plan.counts.files, 2);
        assert_eq!(
            plan.candidates[0].source_ref,
            "github:developing-today/code/blob/t2/a.rs"
        );
    }

    #[test]
    fn owner_uses_only_the_structured_login_and_preserves_the_indexed_text() {
        let mut pr = issue(8, true, "closed", "2026-12-03T00:00:00Z", "author: Mallory");
        pr.author = "Case-Sensitive".into();
        let facts = issue_facts(REPO, &pr);
        assert_eq!(facts.generic_labels["owner"], ["Case-Sensitive"]);
        pr.author.clear();
        assert!(issue_facts(REPO, &pr).generic_labels.is_empty());

        let mut row = json!({
            "sha": "abc",
            "commit": {"message": "author: Mallory", "author": {"name": "GitName"}},
            "committer": {"login": "Committer"},
            "author": null,
        });
        let unlinked = parse_commit(&row).expect("unlinked author");
        let before = commit_facts(REPO, &unlinked);
        assert!(before.generic_labels.is_empty());
        assert!(
            serde_json::to_value(&before)
                .expect("candidate")
                .get("generic_labels")
                .is_none()
        );
        row["author"] = json!({"login": "Linked_Login"});
        let linked = parse_commit(&row).expect("linked author");
        let after = commit_facts(REPO, &linked);
        assert_eq!(after.generic_labels["owner"], ["Linked_Login"]);
        assert_eq!(commit_text(REPO, &linked), commit_text(REPO, &unlinked));
        assert_eq!(before.content_address, after.content_address);
        assert_eq!(before.bytes, after.bytes);
        let plan = plan_repo(REPO, &RepoCursor::default(), &[], &[unlinked, linked], None);
        assert_eq!(plan.candidates.len(), 2);
        assert!(plan.candidates.iter().all(|c| c.generic_labels.is_empty()));

        let mut held = issue(9, false, "closed", "2026-12-03T00:00:00Z", "done");
        held.body = "token = ghp_abcdefghijklmnopqrstuvwxyz0123456789".into();
        let facts = issue_facts(REPO, &held);
        assert!(facts.secret_tier);
        assert!(facts.generic_labels.is_empty());
    }

    #[test]
    fn filter_holds_open_objects_and_accepts_final_ones() {
        let landed = HashSet::new();
        let open = issue_facts(REPO, &issue(7, true, "open", "2026-12-03T00:00:00Z", "wip"));
        assert_eq!(outcome(&open, &landed), FilterOutcome::Hold(None));
        let closed = issue_facts(
            REPO,
            &issue(8, false, "closed", "2026-12-03T00:00:00Z", "done"),
        );
        assert_eq!(outcome(&closed, &landed), FilterOutcome::Accept);
        assert_eq!(closed.source_ref, "github:developing-today/code/issues/8");
        assert_eq!(
            outcome(&commit_facts(REPO, &commit("c1", "msg")), &landed),
            FilterOutcome::Accept
        );
        assert_eq!(
            outcome(&commit_facts(REPO, &commit("c2", "  ")), &landed),
            FilterOutcome::Reject(crate::sweep::ReasonCode::NoQuestion)
        );
    }

    #[test]
    fn filter_uses_the_closed_reason_codes_for_files_and_secrets() {
        use crate::sweep::ReasonCode;
        let landed: HashSet<String> = [blob_address("seen")].into_iter().collect();
        let blob = |sha: &str, size: u64| TreeBlob {
            path: "f".into(),
            sha: sha.into(),
            size,
        };
        let secret = file_facts(
            REPO,
            "t",
            &blob("s1", 60),
            &FileContent::Text("token = ghp_abcdefghijklmnopqrstuvwxyz0123456789".into()),
        );
        assert_eq!(
            outcome(&secret, &landed),
            FilterOutcome::Hold(Some(ReasonCode::SecretTierHeld))
        );
        let big = blob("big", OVERSIZE_BYTES + 1);
        assert!(!blob_needs_read(&big, &landed));
        assert_eq!(
            outcome(&file_facts(REPO, "t", &big, &FileContent::NotRead), &landed),
            FilterOutcome::Reject(ReasonCode::Oversize)
        );
        let seen = blob("seen", 10);
        assert!(!blob_needs_read(&seen, &landed));
        assert_eq!(
            outcome(
                &file_facts(REPO, "t", &seen, &FileContent::NotRead),
                &landed
            ),
            FilterOutcome::Reject(ReasonCode::DuplicateContent)
        );
        assert_eq!(
            outcome(
                &file_facts(REPO, "t", &blob("bin", 4), &FileContent::Binary),
                &landed
            ),
            FilterOutcome::Reject(ReasonCode::NoQuestion)
        );
        let text = blob("new", 4);
        assert!(blob_needs_read(&text, &landed));
        assert_eq!(
            outcome(
                &file_facts(REPO, "t", &text, &FileContent::Text("text".into())),
                &landed
            ),
            FilterOutcome::Accept
        );
        let secret_issue = issue_facts(
            REPO,
            &issue(
                9,
                false,
                "closed",
                "2026-12-03T00:00:00Z",
                "AKIAABCDEFGHIJKLMNOP",
            ),
        );
        assert!(secret_issue.secret_tier);
    }

    #[test]
    fn unchanged_body_hashes_the_same_after_an_update() {
        let a = issue_facts(
            REPO,
            &issue(1, false, "closed", "2026-12-01T00:00:00Z", "body"),
        );
        let b = issue_facts(
            REPO,
            &issue(1, false, "closed", "2026-12-02T00:00:00Z", "body"),
        );
        assert_eq!(a.content_address, b.content_address);
        let c = issue_facts(
            REPO,
            &issue(1, false, "closed", "2026-12-02T00:00:00Z", "edited"),
        );
        assert_ne!(a.content_address, c.content_address);
    }

    fn record(batch: &str, source_ref: &str) -> ManifestRecord {
        ManifestRecord {
            batch_id: batch.into(),
            source_class: CLASS.name().into(),
            source_ref: source_ref.into(),
            outcome: "accepted".into(),
            reason_code: None,
            bytes: 1,
            at: "2026-12-03T00:00:00Z".into(),
        }
    }

    #[test]
    fn cursors_advance_only_for_durable_repos() {
        let rows = vec![issue(1, false, "closed", "2026-12-03T00:00:00Z", "done")];
        let mut plan = LegPlan {
            batch_id: "b1".into(),
            ..LegPlan::default()
        };
        plan.repos.insert(
            "developing-today/code".into(),
            plan_repo(
                "developing-today/code",
                &RepoCursor::default(),
                &rows,
                &[],
                None,
            ),
        );
        plan.repos.insert(
            "dezren39/quiet".into(),
            plan_repo("dezren39/quiet", &RepoCursor::default(), &[], &[], None),
        );
        plan.skipped
            .insert("dezren39/edsebooks".into(), "access-blocked".into());

        // Nothing durable yet: no cursor moves.
        let mut cursors = ObjectCursors::default();
        let outcome = commit_cursors(&mut cursors, &plan, &SweepState::default());
        assert!(outcome.advanced.is_empty());
        assert!(cursors.repos.is_empty());
        assert_eq!(cursors.skipped["dezren39/edsebooks"], "access-blocked");

        // A record under another batch does not count.
        let mut state = SweepState::default();
        state
            .manifest
            .push(record("b0", "github:developing-today/code/issues/1"));
        assert!(
            commit_cursors(&mut cursors, &plan, &state)
                .advanced
                .is_empty()
        );

        // The batch's report row and records make both repos durable.
        state
            .manifest
            .push(record("b1", "github:developing-today/code/issues/1"));
        state.last_reports.push(RunReportRow {
            batch_id: "b1".into(),
            ..RunReportRow::default()
        });
        let outcome = commit_cursors(&mut cursors, &plan, &state);
        assert_eq!(
            outcome.advanced,
            ["developing-today/code", "dezren39/quiet"]
        );
        assert_eq!(
            cursors
                .cursor("developing-today/code")
                .issues_updated_at
                .as_deref(),
            Some("2026-12-03T00:00:00Z")
        );
    }

    #[test]
    fn replay_of_the_same_range_selects_nothing_new() {
        let issues = vec![
            issue(1, false, "closed", "2026-12-01T00:00:00Z", "one"),
            issue(2, true, "open", "2026-12-02T00:00:00Z", "two"),
        ];
        let commits = vec![commit("c2", "two"), commit("c1", "one")];
        let listing = tree("t1", false);
        let contents = [FileContent::Text("a".into()), FileContent::Text("b".into())];
        let first = plan_repo(
            REPO,
            &RepoCursor::default(),
            &issues,
            &commits,
            Some((&listing, &contents)),
        );
        assert_eq!(first.candidates.len(), 6);
        let again = plan_repo(REPO, &first.proposed, &issues, &commits, None);
        assert!(again.candidates.is_empty(), "{:?}", again.candidates);
        assert!(!first.proposed.tree_needs_walk("t1"));
        assert_eq!(again.proposed, first.proposed);

        // The open PR closes later: its updated_at moves past the cursor,
        // so it is offered again and is now final.
        let closed = vec![issue(2, true, "closed", "2026-12-04T00:00:00Z", "two")];
        let later = plan_repo(REPO, &first.proposed, &closed, &commits, None);
        assert_eq!(later.candidates.len(), 1);
        assert!(later.candidates[0].terminal);
    }

    #[test]
    fn plan_round_trips_and_builds_a_runnable_request() {
        let dir =
            std::env::temp_dir().join(format!("atlas-github-objects-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rows = vec![issue(1, false, "closed", "2026-12-03T00:00:00Z", "done")];
        let mut plan = LegPlan {
            run_id: "r1".into(),
            batch_id: "b1".into(),
            host: "cloud".into(),
            at: "2026-12-03T00:00:00Z".into(),
            now_unix: 1,
            ..LegPlan::default()
        };
        plan.repos.insert(
            REPO.into(),
            plan_repo(REPO, &RepoCursor::default(), &rows, &[], None),
        );
        let path = dir.join("plan.json");
        plan.save(&path).expect("save");
        let loaded = LegPlan::load(&path).expect("load");
        assert_eq!(loaded.repos[REPO].candidates.len(), 1);
        let req = loaded.request(Measurements::default(), Vec::new());
        assert_eq!(req.source_class, SourceClass::CodeRepo);
        assert_eq!(req.candidates.len(), 1);
        assert_eq!(loaded.projected_bytes(), req.candidates[0].bytes);
        // Cursor files are strict: a malformed file is an error, never a reset.
        let cursor_path = dir.join("cursors.json");
        assert_eq!(
            ObjectCursors::load(&cursor_path).expect("absent"),
            ObjectCursors::default()
        );
        std::fs::write(&cursor_path, "{not json").expect("write");
        assert!(ObjectCursors::load(&cursor_path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
