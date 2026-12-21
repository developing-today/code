//! In-memory remote repository, GitHub Releases, ledger, clock, and fault
//! injection model for property-based and model-based concurrency tests (MBT).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use crate::attest::sha256_hex;
use crate::grammar::{Sha, UtcStamp};
use crate::ledger::LedgerState;
use crate::plan::{Ancestry, GhReleaseSpec};
use crate::store::{
    BackendError, Clock, Forge, GhAsset, GhRelease, GhReleasePatch, PushResult, PushSet, RawTag,
    RejectInfo, RepoSnapshot, TagStore,
};

/// Hook invoked right before `push_atomic` commits (models concurrent races).
pub type BeforePushHook = Box<dyn FnMut(usize, &mut MemWorld)>;

/// Complete in-memory world representing remote git + ledger + GitHub Releases.
#[derive(Default)]
pub struct MemWorld {
    /// Linear history of `main` commits in chronological order (oldest first).
    pub main_commits: Vec<Sha>,
    /// Extra commits not on `main` (feature branches), mapping `sha -> parent_sha`.
    pub branch_parents: BTreeMap<Sha, Sha>,
    /// Remote `refs/tags/*`.
    pub tags: BTreeMap<String, RawTag>,
    /// Remote ledger tip OID and decoded state.
    pub ledger_tip: Option<String>,
    pub ledger: LedgerState,
    /// GitHub Releases indexed by tag name.
    pub releases: BTreeMap<String, GhRelease>,
    pub assets: BTreeMap<u64, Vec<GhAsset>>,
    pub next_release_id: u64,
    pub latest_release_tag: Option<String>,
    /// Monotone fake clock (unix seconds).
    pub clock_secs: u64,
    pub slept: Vec<Duration>,
    /// Fault-injection knobs:
    pub push_attempts: usize,
    pub lose_ack_remaining: usize,
    pub fail_gh_remaining: usize,
    pub unprovable_main: bool,
    pub unprovable_ancestry: bool,
    pub force_reject_remaining: usize,
    pub before_push_hook: Option<BeforePushHook>,
}

impl MemWorld {
    pub fn new(initial_time_secs: u64) -> Self {
        Self {
            clock_secs: initial_time_secs,
            next_release_id: 1,
            ..Self::default()
        }
    }

    pub fn clone_state(&self) -> Self {
        Self {
            main_commits: self.main_commits.clone(),
            branch_parents: self.branch_parents.clone(),
            tags: self.tags.clone(),
            ledger_tip: self.ledger_tip.clone(),
            ledger: self.ledger.clone(),
            releases: self.releases.clone(),
            assets: self.assets.clone(),
            next_release_id: self.next_release_id,
            latest_release_tag: self.latest_release_tag.clone(),
            clock_secs: self.clock_secs,
            slept: Vec::new(),
            push_attempts: 0,
            lose_ack_remaining: 0,
            fail_gh_remaining: 0,
            unprovable_main: false,
            unprovable_ancestry: false,
            force_reject_remaining: 0,
            before_push_hook: None,
        }
    }

    /// Add a deterministic commit on `main` and return its 40-hex `Sha`.
    pub fn commit_on_main(&mut self, label: &str) -> Sha {
        let hex = sha256_hex(format!("main:{}:{}", self.main_commits.len(), label).as_bytes());
        let sha = Sha::full(&hex[..40]).expect("40 hex");
        self.main_commits.push(sha.clone());
        sha
    }

    /// Add a deterministic commit on a feature branch off `parent`.
    pub fn commit_on_branch(&mut self, parent: &Sha, label: &str) -> Sha {
        let hex = sha256_hex(
            format!("branch:{}:{}:{}", parent, self.branch_parents.len(), label).as_bytes(),
        );
        let sha = Sha::full(&hex[..40]).expect("40 hex");
        self.branch_parents.insert(sha.clone(), parent.clone());
        sha
    }

    pub fn main_head(&self) -> Sha {
        self.main_commits
            .last()
            .cloned()
            .unwrap_or_else(|| Sha::full(&"0".repeat(40)).expect("zero sha"))
    }

    pub fn deterministic_tag_oid(tag_name: &str, commit: &Sha, message: &str) -> String {
        let hex = sha256_hex(format!("tag:{tag_name}:{commit}:{message}").as_bytes());
        hex[..40].to_string()
    }

    pub fn deterministic_ledger_oid(parent: Option<&str>, message: &str, seq: u64) -> String {
        let hex = sha256_hex(format!("ledger:{parent:?}:{seq}:{message}").as_bytes());
        hex[..40].to_string()
    }

    pub fn is_ancestor(&self, older: &Sha, newer: &Sha) -> bool {
        if older == newer {
            return true;
        }
        if let (Some(i_old), Some(i_new)) = (
            self.main_commits.iter().position(|c| c == older),
            self.main_commits.iter().position(|c| c == newer),
        ) {
            return i_old <= i_new;
        }
        let mut cursor = newer.clone();
        let mut visited = BTreeSet::new();
        while visited.insert(cursor.clone()) {
            if let Some(parent) = self.branch_parents.get(&cursor) {
                if parent == older {
                    return true;
                }
                cursor = parent.clone();
            } else if let Some(idx) = self.main_commits.iter().position(|c| c == &cursor) {
                if let Some(i_old) = self.main_commits.iter().position(|c| c == older) {
                    return i_old <= idx;
                }
                return false;
            } else {
                return false;
            }
        }
        false
    }

    pub fn apply_push_atomic(&mut self, set: &PushSet) -> PushResult {
        if self.force_reject_remaining > 0 {
            self.force_reject_remaining -= 1;
            return PushResult::Rejected(RejectInfo {
                ref_name: None,
                reason: "injected CAS rejection".to_string(),
            });
        }

        // Phase 1: validate ALL refs before mutating anything (strict atomicity).
        let mut prepared_tags: Vec<(String, RawTag)> = Vec::with_capacity(set.tags.len());
        for tag in &set.tags {
            let oid = Self::deterministic_tag_oid(&tag.name, &tag.commit, &tag.message);
            if let Some(existing) = self.tags.get(&tag.name) {
                if existing.tag_oid != oid {
                    return PushResult::Rejected(RejectInfo {
                        ref_name: Some(format!("refs/tags/{}", tag.name)),
                        reason: format!("tag '{}' already exists", tag.name),
                    });
                }
                continue;
            }
            prepared_tags.push((
                tag.name.clone(),
                RawTag {
                    tag_oid: oid,
                    commit: tag.commit.clone(),
                    annotated: true,
                    annotation: Some(tag.message.clone()),
                },
            ));
        }

        let mut next_ledger: Option<(String, LedgerState)> = None;
        if let Some(lc) = &set.ledger {
            if self.ledger_tip != lc.expected_tip {
                return PushResult::Rejected(RejectInfo {
                    ref_name: Some("refs/fleet/ledger".to_string()),
                    reason: format!(
                        "non-fast-forward: expected {:?}, actual {:?}",
                        lc.expected_tip, self.ledger_tip
                    ),
                });
            }
            let updated = match self.ledger.apply_delta(&lc.delta) {
                Ok(l) => l,
                Err(reason) => {
                    return PushResult::Rejected(RejectInfo {
                        ref_name: Some("refs/fleet/ledger".to_string()),
                        reason,
                    });
                }
            };
            let new_oid = Self::deterministic_ledger_oid(
                self.ledger_tip.as_deref(),
                &lc.message,
                updated.deploy_seq,
            );
            next_ledger = Some((new_oid, updated));
        }

        // Phase 2: commit atomically.
        for (name, raw) in prepared_tags {
            self.tags.insert(name, raw);
        }
        let tip = if let Some((oid, state)) = next_ledger {
            self.ledger_tip = Some(oid.clone());
            self.ledger = state;
            Some(oid)
        } else {
            self.ledger_tip.clone()
        };

        if self.lose_ack_remaining > 0 {
            self.lose_ack_remaining -= 1;
            return PushResult::Unknown("injected lost ack after atomic commit".to_string());
        }
        PushResult::Landed { ledger_tip: tip }
    }
}

/// Shared handle implementing [`TagStore`], [`Forge`], and [`Clock`].
#[derive(Clone)]
pub struct MemBackend {
    pub world: Rc<RefCell<MemWorld>>,
}

impl MemBackend {
    pub fn new(world: MemWorld) -> Self {
        Self {
            world: Rc::new(RefCell::new(world)),
        }
    }

    pub fn shared(world: Rc<RefCell<MemWorld>>) -> Self {
        Self { world }
    }

    pub fn with_world<R>(&self, f: impl FnOnce(&MemWorld) -> R) -> R {
        f(&self.world.borrow())
    }

    pub fn with_world_mut<R>(&self, f: impl FnOnce(&mut MemWorld) -> R) -> R {
        f(&mut self.world.borrow_mut())
    }
}

impl TagStore for MemBackend {
    fn snapshot(&self, _ledger_ref: &str) -> Result<RepoSnapshot, BackendError> {
        let w = self.world.borrow();
        Ok(RepoSnapshot {
            tags: w.tags.clone(),
            main_head: w.main_head(),
            ledger_tip: w.ledger_tip.clone(),
            ledger: w.ledger.clone(),
        })
    }

    fn on_main(&self, sha: &Sha) -> Result<Option<bool>, BackendError> {
        let w = self.world.borrow();
        if w.unprovable_main {
            return Ok(None);
        }
        Ok(Some(w.main_commits.iter().any(|c| c == sha)))
    }

    fn ancestry(&self, older: &Sha, newer: &Sha) -> Result<Ancestry, BackendError> {
        let w = self.world.borrow();
        if w.unprovable_ancestry {
            return Ok(Ancestry::Unknown);
        }
        if older == newer {
            return Ok(Ancestry::Equal);
        }
        if w.is_ancestor(older, newer) {
            Ok(Ancestry::Ancestor)
        } else {
            Ok(Ancestry::NotAncestor)
        }
    }

    fn push_atomic(&self, _ledger_ref: &str, set: &PushSet) -> Result<PushResult, BackendError> {
        // Extract hook briefly so it can borrow/mutate the world cleanly.
        let (attempt, hook_opt) = {
            let mut w = self.world.borrow_mut();
            w.push_attempts += 1;
            let a = w.push_attempts;
            let h = w.before_push_hook.take();
            (a, h)
        };
        if let Some(mut hook) = hook_opt {
            let mut w = self.world.borrow_mut();
            hook(attempt, &mut w);
            w.before_push_hook = Some(hook);
        }
        let mut w = self.world.borrow_mut();
        Ok(w.apply_push_atomic(set))
    }
}

impl Forge for MemBackend {
    fn release_by_tag(&self, tag: &str) -> Result<Option<GhRelease>, BackendError> {
        Ok(self.world.borrow().releases.get(tag).cloned())
    }

    fn create_release(&self, spec: &GhReleaseSpec) -> Result<GhRelease, BackendError> {
        let mut w = self.world.borrow_mut();
        if w.fail_gh_remaining > 0 {
            w.fail_gh_remaining -= 1;
            return Err(BackendError::CommandFailed(
                "injected GH failure".to_string(),
            ));
        }
        if let Some(existing) = w.releases.get(&spec.tag_name) {
            return Ok(existing.clone());
        }
        let id = w.next_release_id;
        w.next_release_id += 1;
        let rel = GhRelease {
            id,
            tag_name: spec.tag_name.clone(),
            html_url: format!(
                "https://github.com/developing-today/code/releases/tag/{}",
                spec.tag_name
            ),
            prerelease: spec.prerelease,
            make_latest: spec.make_latest && !spec.prerelease,
            body: spec.body.clone(),
        };
        if rel.make_latest {
            w.latest_release_tag = Some(rel.tag_name.clone());
        }
        w.releases.insert(spec.tag_name.clone(), rel.clone());
        Ok(rel)
    }

    fn patch_release(&self, id: u64, patch: &GhReleasePatch) -> Result<GhRelease, BackendError> {
        let mut w = self.world.borrow_mut();
        let Some(rel) = w.releases.values_mut().find(|r| r.id == id) else {
            return Err(BackendError::NotFound(format!("release {id}")));
        };
        rel.prerelease = patch.prerelease;
        rel.make_latest = patch.make_latest && !patch.prerelease;
        rel.body = patch.body.clone();
        let cloned = rel.clone();
        if cloned.make_latest {
            w.latest_release_tag = Some(cloned.tag_name.clone());
        }
        Ok(cloned)
    }

    fn assets(&self, release_id: u64) -> Result<Vec<GhAsset>, BackendError> {
        Ok(self
            .world
            .borrow()
            .assets
            .get(&release_id)
            .cloned()
            .unwrap_or_default())
    }
}

impl Clock for MemBackend {
    fn now(&self) -> UtcStamp {
        let mut w = self.world.borrow_mut();
        let stamp = UtcStamp::from_unix_seconds(w.clock_secs);
        w.clock_secs += 1;
        stamp
    }

    fn sleep(&self, duration: Duration) {
        self.world.borrow_mut().slept.push(duration);
    }

    fn jitter(&self, _max_seconds: u64) -> u64 {
        0
    }
}
