//! Storage traits (`TagStore`, `Forge`, `Clock`), transaction [`Engine`],
//! and real subprocess adapters (`GitCli`, `GhCli`, `SystemClock`).
//!
//! This is the ONLY module in `fleet-release` allowed to touch `std::process`
//! or `std::time::SystemTime`. `GitCli` uses `git push --atomic` and NEVER
//! passes `--force`, `--force-with-lease`, or `+` refspecs for tags or ledger.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bump::DeployKind;
use crate::grammar::{Sha, UnitName, UtcStamp, parse_tag};
use crate::grandfather::{GrandfatherEntry, parse_ls_remote_lines};
use crate::ledger::{
    AuditReport, DEFAULT_LEDGER_REF, DeployRecords, LedgerDelta, LedgerState, audit_ledger,
    build_deploy_records,
};
use crate::plan::{
    Ancestry, Facts, GhReleaseSpec, Refusal, ReleaseRequest, TagState, TxPlan, plan,
};

/// Raw tag read from a git repository snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTag {
    pub tag_oid: String,
    pub commit: Sha,
    pub annotated: bool,
    pub annotation: Option<String>,
}

/// Complete snapshot returned by [`TagStore::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSnapshot {
    pub tags: BTreeMap<String, RawTag>,
    pub main_head: Sha,
    pub ledger_tip: Option<String>,
    pub ledger: LedgerState,
}

/// Tagger/committer identity for deterministic tag and ledger commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            name: "fleet-release[bot]".to_string(),
            email: "fleet-release[bot]@users.noreply.github.com".to_string(),
        }
    }
}

/// New annotated tag to create and push atomically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTag {
    pub name: String,
    pub commit: Sha,
    pub message: String,
    pub tagger: Identity,
    pub at: UtcStamp,
}

/// Atomic ledger fast-forward commit chained onto `expected_tip`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerCommit {
    pub expected_tip: Option<String>,
    pub delta: LedgerDelta,
    pub message: String,
    pub author: Identity,
    pub at: UtcStamp,
}

/// All-or-nothing ref push set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushSet {
    pub tags: Vec<NewTag>,
    pub ledger: Option<LedgerCommit>,
}

/// Rejection metadata (advisory only; engine always re-reads snapshot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectInfo {
    pub ref_name: Option<String>,
    pub reason: String,
}

/// Result of [`TagStore::push_atomic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushResult {
    Landed { ledger_tip: Option<String> },
    Rejected(RejectInfo),
    Unknown(String),
}

/// Backend errors from git or GitHub operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    CommandFailed(String),
    Io(String),
    InvalidData(String),
    AssetConflict(String),
    NotFound(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CommandFailed(s) => write!(f, "command failed: {s}"),
            Self::Io(s) => write!(f, "io error: {s}"),
            Self::InvalidData(s) => write!(f, "invalid data: {s}"),
            Self::AssetConflict(s) => write!(f, "asset conflict: {s}"),
            Self::NotFound(s) => write!(f, "not found: {s}"),
        }
    }
}

impl std::error::Error for BackendError {}

/// Git tag & ledger backend trait.
pub trait TagStore {
    fn snapshot(&self, ledger_ref: &str) -> Result<RepoSnapshot, BackendError>;
    fn on_main(&self, sha: &Sha) -> Result<Option<bool>, BackendError>;
    fn ancestry(&self, older: &Sha, newer: &Sha) -> Result<Ancestry, BackendError>;
    /// Atomic multi-ref push (ALL tags + optional ledger FF land together or none does).
    /// NEVER force-pushes.
    fn push_atomic(&self, ledger_ref: &str, set: &PushSet) -> Result<PushResult, BackendError>;
}

/// GitHub Release metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhRelease {
    pub id: u64,
    pub tag_name: String,
    pub html_url: String,
    pub prerelease: bool,
    pub make_latest: bool,
    pub body: String,
}

/// Patch payload for updating an existing GitHub Release idempotently.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GhReleasePatch {
    pub prerelease: bool,
    pub make_latest: bool,
    pub body: String,
}

/// GitHub Release asset metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhAsset {
    pub name: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// GitHub Releases carrier trait.
pub trait Forge {
    fn release_by_tag(&self, tag: &str) -> Result<Option<GhRelease>, BackendError>;
    /// Idempotent create: 422 `already_exists` returns the existing release.
    fn create_release(&self, spec: &GhReleaseSpec) -> Result<GhRelease, BackendError>;
    fn patch_release(&self, id: u64, patch: &GhReleasePatch) -> Result<GhRelease, BackendError>;
    fn assets(&self, release_id: u64) -> Result<Vec<GhAsset>, BackendError>;
}

/// Clock / sleep / jitter seam for deterministic testing.
pub trait Clock {
    fn now(&self) -> UtcStamp;
    fn sleep(&self, duration: Duration);
    fn jitter(&self, max_seconds: u64) -> u64;
}

/// Real wall-clock implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UtcStamp {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        UtcStamp::from_unix_seconds(secs)
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn jitter(&self, max_seconds: u64) -> u64 {
        if max_seconds == 0 {
            return 0;
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as u64;
        nanos % (max_seconds + 1)
    }
}

/// Engine runtime configuration.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub max_attempts: u32,
    pub backoff_base_s: u64,
    pub jitter_max_s: u64,
    pub ledger_ref: String,
    pub dry_run: bool,
    pub github_sync: bool,
    pub identity: Identity,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            max_attempts: 8,
            backoff_base_s: 2,
            jitter_max_s: 5,
            ledger_ref: DEFAULT_LEDGER_REF.to_string(),
            dry_run: false,
            github_sync: true,
            identity: Identity::default(),
        }
    }
}

/// Engine failure classes (mapped to CLI exit codes 3 / 4 / 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    Refused(Vec<Refusal>),
    CasExhausted { attempts: u32 },
    Backend(BackendError),
    GithubSyncFailed { tags_landed: bool, detail: String },
}

impl From<BackendError> for EngineError {
    fn from(e: BackendError) -> Self {
        Self::Backend(e)
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(rs) => {
                let codes: Vec<&str> = rs.iter().map(Refusal::code).collect();
                write!(f, "refused: {}", codes.join(", "))
            }
            Self::CasExhausted { attempts } => {
                write!(f, "CAS push exhausted after {attempts} attempts")
            }
            Self::Backend(e) => write!(f, "backend error: {e}"),
            Self::GithubSyncFailed {
                tags_landed,
                detail,
            } => write!(
                f,
                "github sync failed (tags_landed={tags_landed}): {detail}"
            ),
        }
    }
}

/// Structured output matching `fleet-release-result/v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseResult {
    pub schema: String,
    pub noop: bool,
    pub dry_run: bool,
    pub kind: DeployKind,
    pub sha: String,
    pub deploy_id: Option<String>,
    pub seq: Option<u64>,
    pub repo_tag: Option<String>,
    pub unit_tags: BTreeMap<String, String>,
    pub prerelease_tags: BTreeMap<String, String>,
    pub skipped_unchanged: Vec<String>,
    pub already_released: BTreeMap<String, String>,
    pub release_urls: BTreeMap<String, String>,
    pub ledger_tip: Option<String>,
    pub attempts: u32,
    pub tags_landed: bool,
    pub github_converged: bool,
}

pub const RELEASE_RESULT_SCHEMA: &str = "fleet-release-result/v1";

/// Request to append a failed/skipped attempt entry (no tags, no `deploy_seq` bump).
#[derive(Debug, Clone)]
pub struct AttemptRequest {
    pub unit: UnitName,
    pub sha: Sha,
    pub outcome: String,
    pub batch: Option<String>,
    pub reason: Option<String>,
}

/// High-level release transaction engine over abstract backends.
pub struct Engine<'a, G: TagStore, H: Forge, C: Clock> {
    pub git: &'a G,
    pub gh: &'a H,
    pub clock: &'a C,
    pub cfg: EngineConfig,
    pub grandfathered: &'a [GrandfatherEntry],
}

impl<'a, G: TagStore, H: Forge, C: Clock> Engine<'a, G, H, C> {
    pub fn release(&self, req: &ReleaseRequest) -> Result<ReleaseResult, EngineError> {
        let known_units = req.enrollment.enrolled.clone();
        for attempt in 1..=self.cfg.max_attempts {
            let snap = self.git.snapshot(&self.cfg.ledger_ref)?;
            let (ts, _) = TagState::build(&snap, &known_units, self.grandfathered);
            let facts = self.gather_facts(&ts, req)?;
            let tx = plan(&ts, &snap.ledger, snap.ledger_tip.as_deref(), &facts, req)
                .map_err(EngineError::Refused)?;

            match tx {
                TxPlan::Noop {
                    kind,
                    repo_tag,
                    unit_tags,
                    prerelease_tags,
                    skipped_unchanged,
                    github,
                } => {
                    let mut release_urls = BTreeMap::new();
                    let mut converged = true;
                    if self.cfg.github_sync && !self.cfg.dry_run {
                        match self.converge_github(&github) {
                            Ok(urls) => release_urls = urls,
                            Err(detail) => {
                                return Err(EngineError::GithubSyncFailed {
                                    tags_landed: true,
                                    detail,
                                });
                            }
                        }
                    } else if self.cfg.dry_run {
                        converged = false;
                    }
                    return Ok(ReleaseResult {
                        schema: RELEASE_RESULT_SCHEMA.to_string(),
                        noop: true,
                        dry_run: self.cfg.dry_run,
                        kind,
                        sha: req.sha.to_string(),
                        deploy_id: None,
                        seq: None,
                        repo_tag,
                        unit_tags,
                        prerelease_tags,
                        skipped_unchanged,
                        already_released: BTreeMap::new(),
                        release_urls,
                        ledger_tip: snap.ledger_tip,
                        attempts: attempt,
                        tags_landed: true,
                        github_converged: converged,
                    });
                }
                TxPlan::Mint(mint) => {
                    let prerelease_tags = mint.prerelease_tags.clone();
                    let unit_tags = mint.unit_tags.clone();
                    let skipped_unchanged = mint.skipped_unchanged.clone();
                    let already_released = mint.already_released.clone();
                    let repo_tag = mint.repo_tag.clone();
                    let seq = mint.seq;
                    let deploy_id = mint.deploy_id.clone();
                    let kind = mint.kind;

                    if self.cfg.dry_run {
                        return Ok(ReleaseResult {
                            schema: RELEASE_RESULT_SCHEMA.to_string(),
                            noop: false,
                            dry_run: true,
                            kind,
                            sha: req.sha.to_string(),
                            deploy_id: Some(deploy_id),
                            seq: Some(seq),
                            repo_tag,
                            unit_tags,
                            prerelease_tags,
                            skipped_unchanged,
                            already_released,
                            release_urls: BTreeMap::new(),
                            ledger_tip: snap.ledger_tip,
                            attempts: attempt,
                            tags_landed: false,
                            github_converged: false,
                        });
                    }

                    let push_set = PushSet {
                        tags: mint
                            .tags
                            .iter()
                            .map(|t| NewTag {
                                name: t.name.clone(),
                                commit: t.commit.clone(),
                                message: t.message.clone(),
                                tagger: self.cfg.identity.clone(),
                                at: req.now.clone(),
                            })
                            .collect(),
                        ledger: Some(LedgerCommit {
                            expected_tip: mint.expected_ledger_tip.clone(),
                            delta: mint.ledger_delta.clone(),
                            message: format!("ledger: deploy {deploy_id} seq {seq}"),
                            author: self.cfg.identity.clone(),
                            at: req.now.clone(),
                        }),
                    };

                    match self.git.push_atomic(&self.cfg.ledger_ref, &push_set)? {
                        PushResult::Landed { ledger_tip } => {
                            let mut release_urls = BTreeMap::new();
                            if self.cfg.github_sync {
                                match self.converge_github(&mint.github) {
                                    Ok(urls) => release_urls = urls,
                                    Err(detail) => {
                                        return Err(EngineError::GithubSyncFailed {
                                            tags_landed: true,
                                            detail,
                                        });
                                    }
                                }
                            }
                            return Ok(ReleaseResult {
                                schema: RELEASE_RESULT_SCHEMA.to_string(),
                                noop: false,
                                dry_run: false,
                                kind,
                                sha: req.sha.to_string(),
                                deploy_id: Some(deploy_id),
                                seq: Some(seq),
                                repo_tag,
                                unit_tags,
                                prerelease_tags,
                                skipped_unchanged,
                                already_released,
                                release_urls,
                                ledger_tip,
                                attempts: attempt,
                                tags_landed: true,
                                github_converged: self.cfg.github_sync,
                            });
                        }
                        PushResult::Rejected(_) | PushResult::Unknown(_) => {
                            if attempt < self.cfg.max_attempts {
                                let jitter = self.clock.jitter(self.cfg.jitter_max_s);
                                let wait = (attempt as u64)
                                    .saturating_mul(self.cfg.backoff_base_s)
                                    .saturating_add(jitter);
                                self.clock.sleep(Duration::from_secs(wait));
                            }
                        }
                    }
                }
            }
        }
        Err(EngineError::CasExhausted {
            attempts: self.cfg.max_attempts,
        })
    }

    /// Record a failed/skipped attempt in the ledger only (never mints tags, never bumps `deploy_seq`).
    pub fn record_attempt(&self, req: &AttemptRequest) -> Result<Option<String>, EngineError> {
        for attempt in 1..=self.cfg.max_attempts {
            let snap = self.git.snapshot(&self.cfg.ledger_ref)?;
            let now = self.clock.now();
            let delta = snap.ledger.delta_for_attempt(
                &req.unit,
                &req.sha,
                &req.outcome,
                req.batch.clone(),
                req.reason.clone(),
                &now,
            );
            let push_set = PushSet {
                tags: Vec::new(),
                ledger: Some(LedgerCommit {
                    expected_tip: snap.ledger_tip,
                    delta,
                    message: format!("ledger: attempt {}@{}", req.unit, req.sha.short(12)),
                    author: self.cfg.identity.clone(),
                    at: now,
                }),
            };
            match self.git.push_atomic(&self.cfg.ledger_ref, &push_set)? {
                PushResult::Landed { ledger_tip } => return Ok(ledger_tip),
                PushResult::Rejected(_) | PushResult::Unknown(_) => {
                    if attempt < self.cfg.max_attempts {
                        let jitter = self.clock.jitter(self.cfg.jitter_max_s);
                        let wait = (attempt as u64)
                            .saturating_mul(self.cfg.backoff_base_s)
                            .saturating_add(jitter);
                        self.clock.sleep(Duration::from_secs(wait));
                    }
                }
            }
        }
        Err(EngineError::CasExhausted {
            attempts: self.cfg.max_attempts,
        })
    }

    /// Emit `deploy-records/v1` for M1's planner (tags win on disagreement).
    pub fn records(
        &self,
        unit_filter: Option<&BTreeSet<UnitName>>,
    ) -> Result<DeployRecords, EngineError> {
        let snap = self.git.snapshot(&self.cfg.ledger_ref)?;
        let known = unit_filter.cloned().unwrap_or_default();
        let (ts, _) = TagState::build(&snap, &known, self.grandfathered);
        let now = self.clock.now();
        Ok(build_deploy_records(
            &ts,
            Some(&snap.ledger),
            snap.ledger_tip,
            &now,
            unit_filter,
        ))
    }

    /// Audit authoritative tags against ledger entries (R-ATT-2, R-CON-2).
    pub fn audit(&self, known_units: &BTreeSet<UnitName>) -> Result<AuditReport, EngineError> {
        let snap = self.git.snapshot(&self.cfg.ledger_ref)?;
        let (ts, _) = TagState::build(&snap, known_units, self.grandfathered);
        Ok(audit_ledger(&ts, &snap.ledger))
    }

    /// Rebuild `state/*` and `deploy_seq` from tags + `log/` (R-PRE-6).
    pub fn rebuild_ledger_state(
        &self,
        known_units: &BTreeSet<UnitName>,
    ) -> Result<Option<String>, EngineError> {
        let snap = self.git.snapshot(&self.cfg.ledger_ref)?;
        let (ts, _) = TagState::build(&snap, known_units, self.grandfathered);
        let (_, delta) = snap.ledger.rebuild_from_tags(&ts);
        let now = self.clock.now();
        let push_set = PushSet {
            tags: Vec::new(),
            ledger: Some(LedgerCommit {
                expected_tip: snap.ledger_tip,
                delta,
                message: "ledger: rebuild state from tags and log".to_string(),
                author: self.cfg.identity.clone(),
                at: now,
            }),
        };
        match self.git.push_atomic(&self.cfg.ledger_ref, &push_set)? {
            PushResult::Landed { ledger_tip } => Ok(ledger_tip),
            PushResult::Rejected(_) | PushResult::Unknown(_) => {
                Err(EngineError::CasExhausted { attempts: 1 })
            }
        }
    }

    fn gather_facts(&self, ts: &TagState, req: &ReleaseRequest) -> Result<Facts, BackendError> {
        let mut facts = Facts::default();
        if matches!(req.stage, crate::plan::Stage::OneGo)
            || matches!(req.stage, crate::plan::Stage::Promote { .. })
        {
            facts.sha_on_main = self.git.on_main(&req.sha)?;
        } else {
            facts.sha_on_main = Some(true);
        }
        for ureq in &req.units {
            if let Some((_, lc_tag)) = ts.last_clean(&ureq.unit) {
                let rel = self.git.ancestry(&lc_tag.commit, &req.sha)?;
                facts
                    .ancestry
                    .insert((lc_tag.commit.clone(), req.sha.clone()), rel);
            }
        }
        Ok(facts)
    }

    fn converge_github(&self, specs: &[GhReleaseSpec]) -> Result<BTreeMap<String, String>, String> {
        let mut urls = BTreeMap::new();
        for spec in specs {
            // R-ORD-4 invariant: prerelease can never be latest.
            if spec.prerelease && spec.make_latest {
                return Err(format!(
                    "internal error: prerelease tag '{}' cannot be marked latest",
                    spec.tag_name
                ));
            }
            let rel = self
                .gh
                .create_release(spec)
                .map_err(|e| format!("create_release {}: {e}", spec.tag_name))?;
            urls.insert(spec.tag_name.clone(), rel.html_url);
        }
        Ok(urls)
    }
}

// ---------------------------------------------------------------------------
// Real subprocess adapters: GitCli & GhCli
// ---------------------------------------------------------------------------

/// Real `git` CLI adapter using `git ls-remote`, `git mktag`, plumbing ledger
/// commits (no worktree mutation), and `git push --atomic` (NEVER `--force`).
#[derive(Debug, Clone)]
pub struct GitCli {
    pub repo_dir: PathBuf,
    pub remote: String,
    pub known_units: BTreeSet<UnitName>,
}

impl GitCli {
    pub fn new(repo_dir: PathBuf, remote: String, known_units: BTreeSet<UnitName>) -> Self {
        Self {
            repo_dir,
            remote,
            known_units,
        }
    }

    fn run_git(&self, args: &[&str], stdin_bytes: Option<&[u8]>) -> Result<String, BackendError> {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(&self.repo_dir).args(args);
        if stdin_bytes.is_some() {
            cmd.stdin(Stdio::piped());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| BackendError::Io(format!("spawn git {:?}: {e}", args)))?;
        if let Some(bytes) = stdin_bytes {
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(bytes)
                    .map_err(|e| BackendError::Io(format!("write stdin git {:?}: {e}", args)))?;
            }
        }
        let out = child
            .wait_with_output()
            .map_err(|e| BackendError::Io(format!("wait git {:?}: {e}", args)))?;
        if !out.status.success() {
            return Err(BackendError::CommandFailed(format!(
                "git {:?} exited {}: {}",
                args,
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn mktag(&self, tag: &NewTag) -> Result<String, BackendError> {
        let unix = tag.at.to_unix_seconds();
        let payload = format!(
            "object {}\ntype commit\ntag {}\ntagger {} <{}> {} +0000\n\n{}\n",
            tag.commit.as_str(),
            tag.name,
            tag.tagger.name,
            tag.tagger.email,
            unix,
            tag.message
        );
        let oid = self.run_git(&["mktag"], Some(payload.as_bytes()))?;
        Ok(oid.trim().to_string())
    }

    fn hash_blob(&self, bytes: &[u8]) -> Result<String, BackendError> {
        let oid = self.run_git(&["hash-object", "-w", "--stdin"], Some(bytes))?;
        Ok(oid.trim().to_string())
    }

    fn build_ledger_commit(
        &self,
        expected_tip: Option<&str>,
        base_files: &BTreeMap<String, Vec<u8>>,
        commit: &LedgerCommit,
        base_ledger: &LedgerState,
    ) -> Result<String, BackendError> {
        let mut merged = base_files.clone();
        let updates = base_ledger
            .render_delta_files(&commit.delta)
            .map_err(BackendError::InvalidData)?;
        for (path, bytes) in updates {
            merged.insert(path, bytes);
        }
        // Build nested git trees bottom-up using mktree.
        let tree_oid = self.write_tree_from_map(&merged)?;
        let mut args = vec!["commit-tree", &tree_oid];
        let parent_owned;
        if let Some(parent) = expected_tip {
            parent_owned = parent.to_string();
            args.push("-p");
            args.push(&parent_owned);
        }
        args.push("-m");
        args.push(&commit.message);
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.repo_dir)
            .args(&args)
            .env("GIT_AUTHOR_NAME", &commit.author.name)
            .env("GIT_AUTHOR_EMAIL", &commit.author.email)
            .env("GIT_COMMITTER_NAME", &commit.author.name)
            .env("GIT_COMMITTER_EMAIL", &commit.author.email);
        let out = cmd
            .output()
            .map_err(|e| BackendError::Io(format!("commit-tree: {e}")))?;
        if !out.status.success() {
            return Err(BackendError::CommandFailed(format!(
                "git commit-tree failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn write_tree_from_map(
        &self,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<String, BackendError> {
        let mut root_entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut subdirs: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
        for (path, bytes) in files {
            if let Some((dir, rest)) = path.split_once('/') {
                subdirs
                    .entry(dir.to_string())
                    .or_default()
                    .insert(rest.to_string(), bytes.clone());
            } else {
                root_entries.insert(path.clone(), bytes.clone());
            }
        }
        let mut mktree_lines = Vec::new();
        for (name, bytes) in root_entries {
            let oid = self.hash_blob(&bytes)?;
            mktree_lines.push(format!("100644 blob {oid}\t{name}"));
        }
        for (dir, children) in subdirs {
            let subtree_oid = self.write_tree_from_map(&children)?;
            mktree_lines.push(format!("040000 tree {subtree_oid}\t{dir}"));
        }
        let stdin_text = format!("{}\n", mktree_lines.join("\n"));
        let oid = self.run_git(&["mktree"], Some(stdin_text.as_bytes()))?;
        Ok(oid.trim().to_string())
    }

    fn read_ledger_tree(
        &self,
        ledger_ref: &str,
    ) -> Result<(Option<String>, BTreeMap<String, Vec<u8>>, LedgerState), BackendError> {
        let ls = self.run_git(&["ls-remote", &self.remote, ledger_ref], None)?;
        let tip = ls
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().next())
            .map(str::to_string);
        let Some(tip_oid) = tip else {
            return Ok((None, BTreeMap::new(), LedgerState::empty()));
        };
        let local_ref = "refs/fleet/ledger-remote";
        let refspec = format!("+{ledger_ref}:{local_ref}");
        self.run_git(&["fetch", "--depth=1", &self.remote, &refspec], None)?;
        let tree_out = self.run_git(&["ls-tree", "-r", "--name-only", &tip_oid], None)?;
        let mut files = BTreeMap::new();
        for rel in tree_out.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let spec = format!("{tip_oid}:{rel}");
            let body = self.run_git(&["show", &spec], None)?;
            files.insert(rel.to_string(), body.into_bytes());
        }
        let state = LedgerState::from_tree(&files).map_err(BackendError::InvalidData)?;
        Ok((Some(tip_oid), files, state))
    }
}

impl TagStore for GitCli {
    fn snapshot(&self, ledger_ref: &str) -> Result<RepoSnapshot, BackendError> {
        let main_out = self.run_git(&["ls-remote", &self.remote, "refs/heads/main"], None)?;
        let main_hex = main_out
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().next())
            .ok_or_else(|| {
                BackendError::InvalidData("remote refs/heads/main missing".to_string())
            })?;
        let main_head =
            Sha::full(main_hex).map_err(|e| BackendError::InvalidData(e.to_string()))?;

        let tags_out = self.run_git(&["ls-remote", "--tags", &self.remote, "refs/tags/*"], None)?;
        let rows = parse_ls_remote_lines(&tags_out);
        let mut tag_oids: BTreeMap<String, String> = BTreeMap::new();
        let mut peeled_commits: BTreeMap<String, String> = BTreeMap::new();
        for (name, oid, is_peeled) in rows {
            if is_peeled {
                peeled_commits.insert(name, oid);
            } else {
                tag_oids.insert(name, oid);
            }
        }

        // Fetch objects only for tags that parse under spec §4 and match known units (fast).
        let mut to_fetch = Vec::new();
        for name in tag_oids.keys() {
            if let Ok(parsed) = parse_tag(name) {
                if self.known_units.is_empty()
                    || parsed.unit.is_repo()
                    || self.known_units.contains(&parsed.unit)
                {
                    to_fetch.push(format!("refs/tags/{name}:refs/tags/{name}"));
                }
            }
        }
        if !to_fetch.is_empty() {
            let mut args = vec!["fetch", "--no-tags", "--depth=1", &self.remote];
            let refs_slice: Vec<&str> = to_fetch.iter().map(String::as_str).collect();
            args.extend(refs_slice);
            // Ignore fetch errors here; missing local annotations stay unattested (fail-closed).
            let _ = self.run_git(&args, None);
        }

        let mut tags = BTreeMap::new();
        for (name, tag_oid) in tag_oids {
            let peeled = peeled_commits.get(&name).unwrap_or(&tag_oid);
            let Ok(commit) = Sha::full(peeled) else {
                continue;
            };
            let annotated = peeled_commits.contains_key(&name);
            let annotation = if annotated && parse_tag(&name).is_ok() {
                self.run_git(&["cat-file", "-p", &tag_oid], None)
                    .ok()
                    .and_then(|raw| {
                        raw.split_once("\n\n")
                            .map(|(_, body)| body.trim().to_string())
                    })
            } else {
                None
            };
            tags.insert(
                name,
                RawTag {
                    tag_oid,
                    commit,
                    annotated,
                    annotation,
                },
            );
        }

        let (ledger_tip, _, ledger) = self.read_ledger_tree(ledger_ref)?;
        Ok(RepoSnapshot {
            tags,
            main_head,
            ledger_tip,
            ledger,
        })
    }

    fn on_main(&self, sha: &Sha) -> Result<Option<bool>, BackendError> {
        match self.run_git(
            &[
                "merge-base",
                "--is-ancestor",
                sha.as_str(),
                "refs/remotes/origin/main",
            ],
            None,
        ) {
            Ok(_) => Ok(Some(true)),
            Err(BackendError::CommandFailed(msg)) if msg.contains("exited exit status: 1:") => {
                Ok(Some(false))
            }
            Err(_) => Ok(None),
        }
    }

    fn ancestry(&self, older: &Sha, newer: &Sha) -> Result<Ancestry, BackendError> {
        if older == newer {
            return Ok(Ancestry::Equal);
        }
        match self.run_git(
            &[
                "merge-base",
                "--is-ancestor",
                older.as_str(),
                newer.as_str(),
            ],
            None,
        ) {
            Ok(_) => Ok(Ancestry::Ancestor),
            Err(BackendError::CommandFailed(msg)) if msg.contains("exited exit status: 1:") => {
                Ok(Ancestry::NotAncestor)
            }
            Err(_) => Ok(Ancestry::Unknown),
        }
    }

    fn push_atomic(&self, ledger_ref: &str, set: &PushSet) -> Result<PushResult, BackendError> {
        let mut refspecs: Vec<String> = Vec::with_capacity(set.tags.len() + 1);
        for tag in &set.tags {
            let oid = self.mktag(tag)?;
            // NO `+`, NO `--force`, NO `--force-with-lease`.
            refspecs.push(format!("{oid}:refs/tags/{}", tag.name));
        }

        let new_ledger_tip = if let Some(lc) = &set.ledger {
            let (cur_tip, base_files, base_ledger) = self.read_ledger_tree(ledger_ref)?;
            if cur_tip != lc.expected_tip {
                return Ok(PushResult::Rejected(RejectInfo {
                    ref_name: Some(ledger_ref.to_string()),
                    reason: format!(
                        "ledger tip moved: expected {:?}, remote has {:?}",
                        lc.expected_tip, cur_tip
                    ),
                }));
            }
            let commit_oid = self.build_ledger_commit(
                lc.expected_tip.as_deref(),
                &base_files,
                lc,
                &base_ledger,
            )?;
            refspecs.push(format!("{commit_oid}:{ledger_ref}"));
            Some(commit_oid)
        } else {
            None
        };

        if refspecs.is_empty() {
            return Ok(PushResult::Landed {
                ledger_tip: new_ledger_tip,
            });
        }

        let mut args = vec!["push", "--atomic", "--porcelain", &self.remote];
        let spec_strs: Vec<&str> = refspecs.iter().map(String::as_str).collect();
        args.extend(spec_strs);
        match self.run_git(&args, None) {
            Ok(_) => Ok(PushResult::Landed {
                ledger_tip: new_ledger_tip,
            }),
            Err(BackendError::CommandFailed(msg)) => {
                if msg.contains("rejected")
                    || msg.contains("already exists")
                    || msg.contains("non-fast-forward")
                    || msg.contains("atomic push failed")
                {
                    Ok(PushResult::Rejected(RejectInfo {
                        ref_name: None,
                        reason: msg,
                    }))
                } else {
                    Ok(PushResult::Unknown(msg))
                }
            }
            Err(e) => Err(e),
        }
    }
}

/// Real `gh api` adapter (supports invoking `gh` directly or `fleet gh`).
#[derive(Debug, Clone)]
pub struct GhCli {
    pub repo: String,
    pub program: String,
    pub prefix_args: Vec<String>,
}

impl GhCli {
    pub fn new(repo: String) -> Self {
        Self {
            repo,
            program: "gh".to_string(),
            prefix_args: Vec::new(),
        }
    }

    pub fn via_fleet(repo: String, fleet_bin: String) -> Self {
        Self {
            repo,
            program: fleet_bin,
            prefix_args: vec!["gh".to_string()],
        }
    }

    fn run_api(&self, args: &[&str], stdin_json: Option<&str>) -> Result<String, BackendError> {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.prefix_args).arg("api").args(args);
        if stdin_json.is_some() {
            cmd.stdin(Stdio::piped());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| BackendError::Io(format!("spawn {} api: {e}", self.program)))?;
        if let Some(body) = stdin_json {
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(body.as_bytes())
                    .map_err(|e| BackendError::Io(format!("write stdin: {e}")))?;
            }
        }
        let out = child
            .wait_with_output()
            .map_err(|e| BackendError::Io(format!("wait {} api: {e}", self.program)))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if err.contains("404") || err.contains("Not Found") {
                return Err(BackendError::NotFound(err));
            }
            return Err(BackendError::CommandFailed(err));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn parse_release(json: &str) -> Result<GhRelease, BackendError> {
        let v: Value =
            serde_json::from_str(json).map_err(|e| BackendError::InvalidData(e.to_string()))?;
        let id = v.get("id").and_then(Value::as_u64).unwrap_or(0);
        let tag_name = v
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let html_url = v
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let prerelease = v
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let body = v
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(GhRelease {
            id,
            tag_name,
            html_url,
            prerelease,
            make_latest: false,
            body,
        })
    }
}

impl Forge for GhCli {
    fn release_by_tag(&self, tag: &str) -> Result<Option<GhRelease>, BackendError> {
        let path = format!("repos/{}/releases/tags/{tag}", self.repo);
        match self.run_api(&[&path], None) {
            Ok(out) => Ok(Some(Self::parse_release(&out)?)),
            Err(BackendError::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn create_release(&self, spec: &GhReleaseSpec) -> Result<GhRelease, BackendError> {
        if let Some(existing) = self.release_by_tag(&spec.tag_name)? {
            return Ok(existing);
        }
        let path = format!("repos/{}/releases", self.repo);
        let payload = serde_json::json!({
            "tag_name": spec.tag_name,
            "name": spec.name,
            "body": spec.body,
            "prerelease": spec.prerelease,
            "make_latest": if spec.make_latest { "true" } else { "false" },
            "draft": false
        });
        let body = serde_json::to_string(&payload)
            .map_err(|e| BackendError::InvalidData(e.to_string()))?;
        match self.run_api(&["--method", "POST", &path, "--input", "-"], Some(&body)) {
            Ok(out) => Self::parse_release(&out),
            Err(BackendError::CommandFailed(msg)) if msg.contains("already_exists") => self
                .release_by_tag(&spec.tag_name)?
                .ok_or_else(|| BackendError::CommandFailed(msg)),
            Err(e) => Err(e),
        }
    }

    fn patch_release(&self, id: u64, patch: &GhReleasePatch) -> Result<GhRelease, BackendError> {
        let path = format!("repos/{}/releases/{id}", self.repo);
        let payload = serde_json::json!({
            "prerelease": patch.prerelease,
            "make_latest": if patch.make_latest { "true" } else { "false" },
            "body": patch.body
        });
        let body = serde_json::to_string(&payload)
            .map_err(|e| BackendError::InvalidData(e.to_string()))?;
        let out = self.run_api(&["--method", "PATCH", &path, "--input", "-"], Some(&body))?;
        Self::parse_release(&out)
    }

    fn assets(&self, release_id: u64) -> Result<Vec<GhAsset>, BackendError> {
        let path = format!("repos/{}/releases/{release_id}/assets", self.repo);
        let out = self.run_api(&[&path], None)?;
        let arr: Vec<Value> =
            serde_json::from_str(&out).map_err(|e| BackendError::InvalidData(e.to_string()))?;
        Ok(arr
            .into_iter()
            .map(|item| GhAsset {
                name: item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                size: item.get("size").and_then(Value::as_u64).unwrap_or(0),
                sha256: item
                    .get("digest")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            })
            .collect())
    }
}
