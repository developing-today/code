//! Pure release/deploy/pre-release planner, `TagState` snapshot view, and
//! fail-closed §11 refusals.
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::attest::{
    AttestStage, Attestation, DEFAULT_GATE_ID, Evidence, GateRun, compute_deploy_id,
};
use crate::bump::{
    ChangeClass, ClassEvidence, DeployKind, Enrollment, RefKind, VersionFileUpdate, derive_kind,
    next_version, plan_version_file_updates, repo_bump, resolve_class,
};
use crate::grammar::{Digest, Sha, Slug, UnitName, UtcStamp, format_tag, parse_tag};
use crate::grandfather::{GrandfatherEntry, is_grandfathered};
use crate::ledger::{
    LastReleasedRecord, LedgerDelta, LedgerLogEntry, LedgerState, UnitLedgerState,
};
use crate::prerelease::{
    make_minted_prerelease, next_counter, prerelease_core_repo, prerelease_core_unit,
    reject_dirty_artifact,
};
use crate::store::RepoSnapshot;
use crate::version::{Core, Counter, Tag, Version, VersionKey};

/// Fail-closed refusals (spec §11 items 1–10 plus concurrency/safety guards).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "kebab-case")]
pub enum Refusal {
    /// §11.1: commit is not reachable from `main` for a clean mint.
    NotOnMain { sha: String },
    /// §11.1: reachability from `main` could not be proved (fail closed).
    NotOnMainUnprovable { sha: String },
    /// §11.2: required gate check missing or not `success`.
    GateNotGreen { unit: String, detail: String },
    /// §11.2: evidence missing for requested unit.
    EvidenceMissing { unit: String },
    /// §11.2: evidence or check `head_sha` does not match requested commit.
    EvidenceStale {
        unit: String,
        expected: Sha,
        found: Sha,
    },
    /// §11.2: evidence envelope disagrees with request.
    EvidenceMismatch { unit: String, field: String },
    /// Live verification failed or missing for non-release-asset destination.
    LiveVerifyFailed { unit: String },
    /// Evidence outcome is not `success`.
    OutcomeNotSuccess { unit: String, outcome: String },
    /// §11.3 / R-BUMP-5: requested version is not `next(u, class)`.
    NotExactlyNext {
        unit: String,
        requested: Option<String>,
        expected: String,
    },
    /// §11.3 / R-TAG-3: tag name already exists at a different commit.
    TagTaken { name: String, at: String },
    /// §11.4 / R-DOM-1: major version is not 0.
    MajorNotZero,
    /// §11.4 / R-DOM-1: minor/patch/counter overflow.
    VersionOverflow { unit: String },
    /// §11.5 / R-KIND-1: declared kind contradicts derived kind.
    KindMismatch { declared: String, derived: String },
    /// §11.6: artifact lacks attested tag at source commit.
    ArtifactUnattested { unit: String, sha: String },
    /// §11.6: artifact self-reported version differs from clean tag.
    ArtifactVersionMismatch {
        unit: String,
        expected: String,
        reported: String,
    },
    /// §11.7 / R-PRE-5: artifact carries `.dirty`.
    DirtyArtifact { unit: String },
    /// §11.8 / R-PRE-6: counter sources (tags / ledger) unreadable.
    CounterSourceUnreadable { detail: String },
    /// §11.9 / §7.3.1: slug empty after normalization.
    EmptySlug { input: String },
    /// §11.10: unit is not enrolled in registry.
    UnknownUnit { unit: String },
    /// Overlapping batch guard: older SHA must never overwrite newer release.
    StaleSha {
        unit: String,
        release_sha: String,
        newer_release: String,
        newer_sha: String,
    },
    /// Same `(unit, sha)` requested with a different artifact digest.
    DigestMismatch {
        unit: String,
        sha: String,
        existing: String,
        requested: String,
    },
    /// Promote source prerelease tag is invalid or missing.
    PromoteSourceInvalid { tag: String, reason: String },
    /// Frozen/renamed unit line (§11.4).
    UnitFrozen { unit: String },
    /// Ledger tree could not be parsed.
    LedgerUnreadable { detail: String },
    /// Empty unit set requested.
    EmptyTargets,
}

impl Refusal {
    /// Stable kebab-case refusal code for JSON output and logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotOnMain { .. } => "not-on-main",
            Self::NotOnMainUnprovable { .. } => "not-on-main-unprovable",
            Self::GateNotGreen { .. } => "gate-not-green",
            Self::EvidenceMissing { .. } => "evidence-missing",
            Self::EvidenceStale { .. } => "evidence-stale",
            Self::EvidenceMismatch { .. } => "evidence-mismatch",
            Self::LiveVerifyFailed { .. } => "live-verify-failed",
            Self::OutcomeNotSuccess { .. } => "outcome-not-success",
            Self::NotExactlyNext { .. } => "not-exactly-next",
            Self::TagTaken { .. } => "tag-taken",
            Self::MajorNotZero => "major-not-zero",
            Self::VersionOverflow { .. } => "version-overflow",
            Self::KindMismatch { .. } => "kind-mismatch",
            Self::ArtifactUnattested { .. } => "artifact-unattested",
            Self::ArtifactVersionMismatch { .. } => "artifact-version-mismatch",
            Self::DirtyArtifact { .. } => "dirty-artifact",
            Self::CounterSourceUnreadable { .. } => "counter-source-unreadable",
            Self::EmptySlug { .. } => "empty-slug",
            Self::UnknownUnit { .. } => "unknown-unit",
            Self::StaleSha { .. } => "stale-sha",
            Self::DigestMismatch { .. } => "digest-mismatch",
            Self::PromoteSourceInvalid { .. } => "promote-source-invalid",
            Self::UnitFrozen { .. } => "unit-frozen",
            Self::LedgerUnreadable { .. } => "ledger-unreadable",
            Self::EmptyTargets => "empty-targets",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}",
            self.code(),
            serde_json::to_string(self).unwrap_or_default()
        )
    }
}

/// How an accepted tag was authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagAttestation {
    Attested(Attestation),
    Grandfathered,
}

/// An accepted release tag in [`TagState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestedTag {
    pub tag_name: String,
    pub commit: Sha,
    pub att: TagAttestation,
}

/// Diagnostic emitted when building [`TagState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagDiagnostic {
    pub tag: String,
    pub reason: String,
}

/// The only reader of a [`RepoSnapshot`]: filters to conforming, annotated,
/// attested (or commit-pinned grandfathered) tags (R-DOM-3, R-TAG-2).
#[derive(Debug, Clone, Default)]
pub struct TagState {
    by_unit: BTreeMap<UnitName, BTreeMap<VersionKey, AttestedTag>>,
    by_full_name: BTreeMap<String, AttestedTag>,
    all_raw_commits: BTreeMap<String, Sha>,
}

impl TagState {
    /// Build a clean [`TagState`] from a raw repository snapshot.
    ///
    /// Ignores (with optional diagnostics):
    /// - tags not matching spec §4 grammar (R-DOM-3)
    /// - lightweight tags (R-TAG-2)
    /// - annotated tags lacking a valid `release-attestation:v1` (unless
    ///   matched by a commit-pinned `GrandfatherEntry`)
    /// - attestations whose `(unit, version, commit)` disagree with the tag
    /// - tags for units outside `known_units` (when `known_units` is non-empty)
    pub fn build(
        snap: &RepoSnapshot,
        known_units: &BTreeSet<UnitName>,
        grandfathered: &[GrandfatherEntry],
    ) -> (Self, Vec<TagDiagnostic>) {
        let mut state = Self::default();
        let mut diags = Vec::new();
        for (name, raw) in &snap.tags {
            state
                .all_raw_commits
                .insert(name.clone(), raw.commit.clone());
            let parsed = match parse_tag(name) {
                Ok(t) => t,
                Err(_) => continue, // R-DOM-3: silently ignore non-conforming tags
            };
            if !known_units.is_empty()
                && !parsed.unit.is_repo()
                && !known_units.contains(&parsed.unit)
            {
                diags.push(TagDiagnostic {
                    tag: name.clone(),
                    reason: format!("unit '{}' not in known unit set", parsed.unit),
                });
                continue;
            }
            if !raw.annotated {
                diags.push(TagDiagnostic {
                    tag: name.clone(),
                    reason: "lightweight tag ignored (R-TAG-2)".to_string(),
                });
                continue;
            }
            let att_kind = if let Some(msg) = &raw.annotation {
                match Attestation::parse(msg) {
                    Some(att) if att.verify_tag(&parsed, &raw.commit) => {
                        TagAttestation::Attested(att)
                    }
                    Some(_) => {
                        diags.push(TagDiagnostic {
                            tag: name.clone(),
                            reason: "attestation disagrees with tag (unit, version, or commit)"
                                .to_string(),
                        });
                        continue;
                    }
                    None if is_grandfathered(grandfathered, name, &raw.commit) => {
                        TagAttestation::Grandfathered
                    }
                    None => {
                        diags.push(TagDiagnostic {
                            tag: name.clone(),
                            reason: "annotated tag lacks valid release-attestation:v1 (R-TAG-2)"
                                .to_string(),
                        });
                        continue;
                    }
                }
            } else if is_grandfathered(grandfathered, name, &raw.commit) {
                TagAttestation::Grandfathered
            } else {
                diags.push(TagDiagnostic {
                    tag: name.clone(),
                    reason: "missing tag annotation body (R-TAG-2)".to_string(),
                });
                continue;
            };

            let entry = AttestedTag {
                tag_name: name.clone(),
                commit: raw.commit.clone(),
                att: att_kind,
            };
            state.by_full_name.insert(name.clone(), entry.clone());
            state
                .by_unit
                .entry(parsed.unit)
                .or_default()
                .insert(VersionKey::new(parsed.version), entry);
        }
        (state, diags)
    }

    pub fn last_clean(&self, unit: &UnitName) -> Option<(Core, &AttestedTag)> {
        let map = self.by_unit.get(unit)?;
        map.iter()
            .filter_map(|(vk, att)| match vk.version {
                Version::Clean(c) => Some((c, att)),
                Version::Pre { .. } => None,
            })
            .next_back()
    }

    pub fn all_last_clean(&self) -> Vec<(UnitName, Core, AttestedTag)> {
        let mut out = Vec::new();
        for unit in self.by_unit.keys() {
            if let Some((core, tag)) = self.last_clean(unit) {
                out.push((unit.clone(), core, tag.clone()));
            }
        }
        out
    }

    pub fn all_attested_tags(&self) -> Vec<(UnitName, Version, AttestedTag)> {
        let mut out = Vec::new();
        for (unit, map) in &self.by_unit {
            for (vk, tag) in map {
                out.push((unit.clone(), vk.version.clone(), tag.clone()));
            }
        }
        out
    }

    pub fn get_tag(&self, full_name: &str) -> Option<&AttestedTag> {
        self.by_full_name.get(full_name)
    }

    pub fn raw_commit(&self, full_name: &str) -> Option<&Sha> {
        self.all_raw_commits.get(full_name)
    }

    pub fn has_tag_at_commit(&self, full_name: &str, commit: &Sha) -> bool {
        self.by_full_name
            .get(full_name)
            .is_some_and(|t| &t.commit == commit)
    }

    pub fn clean_tags_of(&self, unit: &UnitName) -> Vec<(Core, &AttestedTag)> {
        let Some(map) = self.by_unit.get(unit) else {
            return Vec::new();
        };
        map.iter()
            .filter_map(|(vk, att)| match vk.version {
                Version::Clean(c) => Some((c, att)),
                Version::Pre { .. } => None,
            })
            .collect()
    }

    pub fn prereleases_for_line(
        &self,
        unit: &UnitName,
        core: Core,
        branch: &Slug,
    ) -> Vec<(Counter, u64, &AttestedTag)> {
        let Some(map) = self.by_unit.get(unit) else {
            return Vec::new();
        };
        map.iter()
            .filter_map(|(vk, att)| match &vk.version {
                Version::Pre { core: c, pre } if *c == core && &pre.meta.branch == branch => {
                    let seq = match &att.att {
                        TagAttestation::Attested(a) => a.seq.unwrap_or(0),
                        TagAttestation::Grandfathered => 0,
                    };
                    Some((pre.counter, seq, att))
                }
                _ => None,
            })
            .collect()
    }

    pub fn max_prerelease_counter_and_seq(
        &self,
        unit: &UnitName,
        core: Core,
        branch: &Slug,
    ) -> Option<(Counter, u64)> {
        let mut best: Option<(Counter, u64)> = None;
        for (c, seq, _) in self.prereleases_for_line(unit, core, branch) {
            match best {
                None => best = Some((c, seq)),
                Some((bc, bs)) if c > bc || (c == bc && seq > bs) => best = Some((c, seq)),
                _ => {}
            }
        }
        best
    }

    pub fn at_commit(&self, unit: &UnitName, sha: &Sha) -> Vec<(Version, &AttestedTag)> {
        let Some(map) = self.by_unit.get(unit) else {
            return Vec::new();
        };
        map.iter()
            .filter(|(_, att)| &att.commit == sha)
            .map(|(vk, att)| (vk.version.clone(), att))
            .collect()
    }

    pub fn max_seq(&self) -> u64 {
        let mut max_s = 0u64;
        for tag in self.by_full_name.values() {
            if let TagAttestation::Attested(att) = &tag.att {
                if let Some(seq) = att.seq {
                    if seq > max_s {
                        max_s = seq;
                    }
                }
            }
        }
        max_s
    }

    pub fn known_units(&self) -> BTreeSet<UnitName> {
        self.by_unit.keys().cloned().collect()
    }

    pub fn total_tag_count(&self) -> usize {
        self.by_full_name.len()
    }
}

/// Commit ancestry relation between `(older, newer)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ancestry {
    Equal,
    Ancestor,
    NotAncestor,
    Unknown,
}

/// External facts queried by the engine before calling the pure planner.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// Whether `req.sha` is reachable from `refs/heads/main`. `None` => refuse.
    pub sha_on_main: Option<bool>,
    /// Pre-queried ancestry `(older, newer) -> Ancestry`.
    pub ancestry: BTreeMap<(Sha, Sha), Ancestry>,
}

impl Facts {
    pub fn lookup_ancestry(&self, older: &Sha, newer: &Sha) -> Ancestry {
        if older == newer {
            return Ancestry::Equal;
        }
        self.ancestry
            .get(&(older.clone(), newer.clone()))
            .copied()
            .unwrap_or(Ancestry::Unknown)
    }
}

/// Per-unit request inside a [`ReleaseRequest`].
#[derive(Debug, Clone)]
pub struct UnitRequest {
    pub unit: UnitName,
    pub artifact: Digest,
    pub input_hash: Option<Digest>,
    pub evidence: Evidence,
    pub class: ClassEvidence,
    pub include_unchanged: bool,
    /// Optional explicit version override (used only for adversarial R-BUMP-5 tests).
    pub requested_core: Option<Core>,
}

/// Pipeline stage requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// Mint prerelease `-dev.N+meta` tags only (R-PRE-1 / §7.2).
    PreReleaseOnly,
    /// Mint prerelease + clean tags at one commit (default `fleet release`).
    OneGo,
    /// Promote an existing minted repo prerelease tag to clean tags (R-PRE-7).
    Promote { from: String },
}

/// Complete release/deploy/pre-release input to the pure planner.
#[derive(Debug, Clone)]
pub struct ReleaseRequest {
    pub sha: Sha,
    pub ref_kind: RefKind,
    pub declared_kind: Option<DeployKind>,
    pub units: Vec<UnitRequest>,
    pub stage: Stage,
    pub latest: bool,
    pub actor: Slug,
    pub run: Option<(u64, u32)>,
    pub tool: String,
    pub now: UtcStamp,
    pub enrollment: Enrollment,
    pub batch: Option<String>,
}

/// One annotated tag planned for atomic creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTag {
    pub name: String,
    pub unit: UnitName,
    pub version: Version,
    pub commit: Sha,
    pub message: String,
    pub is_repo: bool,
}

/// Desired GitHub Release specification (converged idempotently after tags land).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhReleaseSpec {
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub prerelease: bool,
    pub make_latest: bool,
    pub commit: Sha,
}

/// Result of a planned mint transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintPlan {
    pub tags: Vec<PlannedTag>,
    pub repo_tag: Option<String>,
    pub unit_tags: BTreeMap<String, String>,
    pub prerelease_tags: BTreeMap<String, String>,
    pub skipped_unchanged: Vec<String>,
    pub already_released: BTreeMap<String, String>,
    pub version_file_updates: Vec<VersionFileUpdate>,
    pub ledger_delta: LedgerDelta,
    pub seq: u64,
    pub deploy_id: String,
    pub kind: DeployKind,
    pub expected_ledger_tip: Option<String>,
    pub github: Vec<GhReleaseSpec>,
}

/// Output of the pure planner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxPlan {
    /// Idempotent no-op: matching `(unit, sha, artifact)` tags already exist.
    Noop {
        kind: DeployKind,
        repo_tag: Option<String>,
        unit_tags: BTreeMap<String, String>,
        prerelease_tags: BTreeMap<String, String>,
        skipped_unchanged: Vec<String>,
        github: Vec<GhReleaseSpec>,
    },
    /// Mint all tags and ledger delta atomically.
    Mint(Box<MintPlan>),
}

/// Alias matching design handoff naming.
pub fn plan_release(
    ts: &TagState,
    ledger: &LedgerState,
    ledger_tip: Option<&str>,
    facts: &Facts,
    req: &ReleaseRequest,
) -> Result<TxPlan, Vec<Refusal>> {
    plan(ts, ledger, ledger_tip, facts, req)
}

/// Pure release planner: `(TagState, LedgerState, Facts, ReleaseRequest) -> TxPlan | Vec<Refusal>`.
///
/// Guarantees:
/// - Fail-closed: returns ALL discovered refusals without partial mints.
/// - Idempotent on `(unit, sha, artifact_digest)` (R-CON-3).
/// - Enforces `sha_on_main == Some(true)` for any clean mint (§11.1).
/// - Enforces per-unit ancestry: older SHA never overwrites newer release (`StaleSha`).
/// - Rejects `.dirty` artifacts (§11.7 / R-PRE-5).
/// - Computes `seq = max(ledger.deploy_seq, ts.max_seq()) + 1` (R-PRE-2 / R-PRE-6).
pub fn plan(
    ts: &TagState,
    ledger: &LedgerState,
    ledger_tip: Option<&str>,
    facts: &Facts,
    req: &ReleaseRequest,
) -> Result<TxPlan, Vec<Refusal>> {
    if let Stage::Promote { from } = &req.stage {
        return plan_promote(ts, ledger, ledger_tip, facts, req, from);
    }

    let mut refusals = Vec::new();
    if req.units.is_empty() {
        return Err(vec![Refusal::EmptyTargets]);
    }

    let is_clean_stage = matches!(req.stage, Stage::OneGo);
    let mut target_set = BTreeSet::new();
    let mut unit_gate_runs: BTreeMap<UnitName, Vec<GateRun>> = BTreeMap::new();
    let mut unit_artifacts: BTreeMap<UnitName, Digest> = BTreeMap::new();

    // (1) Request & evidence validation.
    for ureq in &req.units {
        target_set.insert(ureq.unit.clone());
        if !req.enrollment.is_enrolled(&ureq.unit) {
            refusals.push(Refusal::UnknownUnit {
                unit: ureq.unit.to_string(),
            });
            continue;
        }
        if req.enrollment.is_frozen(&ureq.unit) {
            refusals.push(Refusal::UnitFrozen {
                unit: ureq.unit.to_string(),
            });
            continue;
        }
        if let Err(r) = reject_dirty_artifact(&ureq.unit, ureq.evidence.reported_version.as_deref())
        {
            refusals.push(r);
        }
        match ureq.evidence.validate(&ureq.unit, &req.sha, &ureq.artifact) {
            Ok(runs) => {
                unit_gate_runs.insert(ureq.unit.clone(), runs);
            }
            Err(mut rs) => refusals.append(&mut rs),
        }
        unit_artifacts.insert(ureq.unit.clone(), ureq.artifact.clone());
    }

    // (2) Main-branch requirement & kind derivation.
    let kind = match derive_kind(
        &req.ref_kind,
        &target_set,
        &req.enrollment,
        req.declared_kind,
    ) {
        Ok(k) => k,
        Err(r) => {
            refusals.push(r);
            DeployKind::Standard
        }
    };

    if is_clean_stage && kind != DeployKind::Feature {
        match facts.sha_on_main {
            Some(true) => {}
            Some(false) => refusals.push(Refusal::NotOnMain {
                sha: req.sha.to_string(),
            }),
            None => refusals.push(Refusal::NotOnMainUnprovable {
                sha: req.sha.to_string(),
            }),
        }
    }

    if !refusals.is_empty() {
        return Err(refusals);
    }

    let mint_clean = is_clean_stage && kind != DeployKind::Feature;
    let tip_seq = ledger.deploy_seq.max(ts.max_seq());
    let next_seq = tip_seq + 1;
    let ref_slug = req.ref_kind.slug();
    let repo_unit = UnitName::repo();
    let last_clean_repo = ts.last_clean(&repo_unit).map(|(c, _)| c);

    // (3) Per-unit idempotency, staleness, change detection, and version computation.
    let mut to_mint_units: Vec<(&UnitRequest, ChangeClass, Core, Vec<GateRun>)> = Vec::new();
    let mut already_released: BTreeMap<String, String> = BTreeMap::new();
    let mut already_prereleased: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped_unchanged: Vec<String> = Vec::new();

    for ureq in &req.units {
        let existing_at_sha = ts.at_commit(&ureq.unit, &req.sha);
        let mut matched_same_clean: Option<String> = None;
        let mut matched_same_pre: Option<String> = None;

        for (ver, tagged) in &existing_at_sha {
            if let TagAttestation::Attested(att) = &tagged.att {
                if let Some(existing_art) = &att.artifact {
                    if existing_art == &ureq.artifact {
                        if ver.is_clean() {
                            matched_same_clean = Some(tagged.tag_name.clone());
                        } else {
                            matched_same_pre = Some(tagged.tag_name.clone());
                        }
                    } else if (mint_clean && ver.is_clean()) || (!mint_clean && !ver.is_clean()) {
                        refusals.push(Refusal::DigestMismatch {
                            unit: ureq.unit.to_string(),
                            sha: req.sha.to_string(),
                            existing: existing_art.to_string(),
                            requested: ureq.artifact.to_string(),
                        });
                    }
                }
            }
        }

        if mint_clean {
            if let Some(existing_tag) = matched_same_clean {
                already_released.insert(ureq.unit.to_string(), existing_tag);
                if let Some(pre_tag) = matched_same_pre {
                    already_prereleased.insert(ureq.unit.to_string(), pre_tag);
                }
                continue;
            }
        } else if let Some(existing_pre) = matched_same_pre {
            // Check whether any intervening deploy occurred since that prerelease (R-PRE-2 / R-CON-3).
            let existing_seq = existing_at_sha
                .iter()
                .find(|(_, t)| t.tag_name == existing_pre)
                .and_then(|(_, t)| match &t.att {
                    TagAttestation::Attested(a) => a.seq,
                    TagAttestation::Grandfathered => None,
                })
                .unwrap_or(0);
            if existing_seq == tip_seq || !ts.at_commit(&repo_unit, &req.sha).is_empty() {
                already_prereleased.insert(ureq.unit.to_string(), existing_pre);
                continue;
            }
        }

        // Check staleness (older SHA must never overwrite newer release) for clean mints.
        let last_clean_unit = ts.last_clean(&ureq.unit);
        if mint_clean {
            if let Some((lc_core, lc_tag)) = last_clean_unit {
                match facts.lookup_ancestry(&lc_tag.commit, &req.sha) {
                    Ancestry::Equal | Ancestry::Ancestor => {}
                    Ancestry::NotAncestor => {
                        refusals.push(Refusal::StaleSha {
                            unit: ureq.unit.to_string(),
                            release_sha: req.sha.to_string(),
                            newer_release: format!("{}/v{}", ureq.unit, lc_core),
                            newer_sha: lc_tag.commit.to_string(),
                        });
                        continue;
                    }
                    Ancestry::Unknown => {
                        refusals.push(Refusal::StaleSha {
                            unit: ureq.unit.to_string(),
                            release_sha: req.sha.to_string(),
                            newer_release: format!("{}/v{}", ureq.unit, lc_core),
                            newer_sha: lc_tag.commit.to_string(),
                        });
                        continue;
                    }
                }
            }
        }

        // Check whether unit inputs changed relative to last clean attestation (R-BUMP-4).
        if mint_clean && !ureq.include_unchanged {
            if let (Some(req_ih), Some((_, lc_tag))) = (&ureq.input_hash, last_clean_unit) {
                if let TagAttestation::Attested(att) = &lc_tag.att {
                    if att.input_hash.as_ref() == Some(req_ih) {
                        skipped_unchanged.push(ureq.unit.to_string());
                        continue;
                    }
                }
            }
        }

        let class = resolve_class(&ureq.class);
        let lc_core = last_clean_unit.map(|(c, _)| c);
        let expected_core = if mint_clean {
            match next_version(lc_core, class, &ureq.unit) {
                Ok(c) => c,
                Err(r) => {
                    refusals.push(r);
                    continue;
                }
            }
        } else {
            match prerelease_core_unit(lc_core, class, &ureq.unit) {
                Ok(c) => c,
                Err(r) => {
                    refusals.push(r);
                    continue;
                }
            }
        };

        if let Some(req_core) = ureq.requested_core {
            if req_core != expected_core {
                refusals.push(Refusal::NotExactlyNext {
                    unit: ureq.unit.to_string(),
                    requested: Some(req_core.to_string()),
                    expected: expected_core.to_string(),
                });
                continue;
            }
        }

        // Verify clean artifact self-reported version matches target clean tag (§11.6).
        if mint_clean {
            if let Some(rep) = &ureq.evidence.reported_version {
                let expected_str = expected_core.bare_string();
                let norm = rep.strip_prefix('v').unwrap_or(rep);
                if norm != expected_str && !norm.starts_with(&format!("{expected_str}-")) {
                    // Only refuse when reported_version is a clean semver contradicting target.
                    if crate::grammar::parse_core(norm).is_ok() {
                        refusals.push(Refusal::ArtifactVersionMismatch {
                            unit: ureq.unit.to_string(),
                            expected: expected_str,
                            reported: rep.clone(),
                        });
                        continue;
                    }
                }
            }
        }

        let runs = unit_gate_runs.remove(&ureq.unit).unwrap_or_default();
        to_mint_units.push((ureq, class, expected_core, runs));
    }

    if !refusals.is_empty() {
        return Err(refusals);
    }

    // (4) Idempotent no-op check (R-CON-3).
    if to_mint_units.is_empty() {
        let existing_repo_tag = ts
            .at_commit(&repo_unit, &req.sha)
            .into_iter()
            .find(|(v, _)| {
                if mint_clean {
                    v.is_clean()
                } else {
                    !v.is_clean()
                }
            })
            .map(|(_, t)| t.tag_name.clone());

        let mut gh = Vec::new();
        if let Some(rtag) = &existing_repo_tag {
            let prerelease = !mint_clean;
            let make_latest = mint_clean && req.latest;
            gh.push(GhReleaseSpec {
                tag_name: rtag.clone(),
                name: rtag.clone(),
                body: format!("Release {rtag} at {}", req.sha),
                prerelease,
                make_latest,
                commit: req.sha.clone(),
            });
        }
        return Ok(TxPlan::Noop {
            kind,
            repo_tag: existing_repo_tag,
            unit_tags: already_released,
            prerelease_tags: already_prereleased,
            skipped_unchanged,
            github: gh,
        });
    }

    // (5) Compute repo core, deploy id, tags, ledger delta, and GH release specs.
    let repo_core = if mint_clean {
        repo_bump(last_clean_repo, kind).map_err(|r| vec![r])?
    } else {
        prerelease_core_repo(last_clean_repo, kind).map_err(|r| vec![r])?
    };

    let deploy_id = compute_deploy_id(kind, &req.sha, &unit_artifacts);
    let mut planned_tags: Vec<PlannedTag> = Vec::new();
    let mut minted_unit_clean_tags: BTreeMap<String, String> = BTreeMap::new();
    let mut minted_unit_pre_tags: BTreeMap<String, String> = BTreeMap::new();
    let mut minted_clean_cores: Vec<(UnitName, Core)> = Vec::new();
    let mut all_gate_runs: Vec<GateRun> = Vec::new();
    let mut seen_runs: BTreeSet<(String, u64)> = BTreeSet::new();

    let log_path = format!("log/{}.jsonl", req.now.to_year_month());
    let mut log_entries: Vec<LedgerLogEntry> = Vec::new();
    let mut unit_states: BTreeMap<String, UnitLedgerState> = BTreeMap::new();
    let mut evidence_files: BTreeMap<String, String> = BTreeMap::new();

    for (ureq, class, core, runs) in &to_mint_units {
        for r in runs {
            if seen_runs.insert((r.name.clone(), r.run_id)) {
                all_gate_runs.push(r.clone());
            }
        }
        let ev_digest = ureq.evidence.digest().ok();
        let ev_path = LedgerState::evidence_path(&ureq.unit, &req.sha, &deploy_id);
        if let Ok(canon) = ureq.evidence.canonical_json() {
            evidence_files.insert(ev_path, canon);
        }

        // Always mint unit prerelease tag first (R-PRE-1).
        let prev_pre = ts.max_prerelease_counter_and_seq(&ureq.unit, *core, &ref_slug);
        let counter = next_counter(prev_pre, tip_seq, &ureq.unit).map_err(|r| vec![r])?;
        let pre_ver = make_minted_prerelease(
            *core,
            counter,
            ref_slug.clone(),
            req.sha.clone(),
            req.actor.clone(),
            req.now.clone(),
            req.run,
        );
        let pre_tag_struct = Tag {
            unit: ureq.unit.clone(),
            version: pre_ver.clone(),
        };
        let pre_tag_name = format_tag(&pre_tag_struct);
        let pre_att = Attestation {
            unit: ureq.unit.clone(),
            version: pre_ver.clone(),
            commit: req.sha.clone(),
            gate: DEFAULT_GATE_ID.to_string(),
            runs: runs.clone(),
            actor: req.actor.to_string(),
            tool: req.tool.clone(),
            at: req.now.clone(),
            kind: Some(kind),
            stage: Some(AttestStage::PreRelease),
            seq: Some(next_seq),
            deploy_id: Some(deploy_id.clone()),
            artifact: Some(ureq.artifact.clone()),
            input_hash: ureq.input_hash.clone(),
            class: Some(*class),
            evidence_digest: ev_digest.clone(),
            unit_tags: Vec::new(),
        };
        check_tag_slot_free(ts, &pre_tag_name, &req.sha, &mut refusals);
        planned_tags.push(PlannedTag {
            name: pre_tag_name.clone(),
            unit: ureq.unit.clone(),
            version: pre_ver.clone(),
            commit: req.sha.clone(),
            message: pre_att.compose(),
            is_repo: false,
        });
        minted_unit_pre_tags.insert(ureq.unit.to_string(), pre_tag_name.clone());
        log_entries.push(LedgerLogEntry::Tag {
            unit: ureq.unit.to_string(),
            version: pre_ver.to_string(),
            commit: req.sha.to_string(),
            tag_oid: None,
            seq: next_seq,
            deploy: deploy_id.clone(),
            stage: AttestStage::PreRelease,
            artifact: Some(ureq.artifact.to_string()),
            input_hash: ureq.input_hash.as_ref().map(Digest::to_string),
            class: Some(*class),
            evidence: ev_digest.as_ref().map(Digest::to_string),
            at: req.now.to_rfc3339(),
            actor: req.actor.to_string(),
        });

        let mut ustate = ledger
            .units
            .get(ureq.unit.as_str())
            .cloned()
            .unwrap_or_else(|| UnitLedgerState::empty(&ureq.unit));

        if mint_clean {
            let clean_ver = Version::Clean(*core);
            let clean_tag_struct = Tag {
                unit: ureq.unit.clone(),
                version: clean_ver.clone(),
            };
            let clean_tag_name = format_tag(&clean_tag_struct);
            let clean_att = Attestation {
                unit: ureq.unit.clone(),
                version: clean_ver.clone(),
                commit: req.sha.clone(),
                gate: DEFAULT_GATE_ID.to_string(),
                runs: runs.clone(),
                actor: req.actor.to_string(),
                tool: req.tool.clone(),
                at: req.now.clone(),
                kind: Some(kind),
                stage: Some(AttestStage::Release),
                seq: Some(next_seq),
                deploy_id: Some(deploy_id.clone()),
                artifact: Some(ureq.artifact.clone()),
                input_hash: ureq.input_hash.clone(),
                class: Some(*class),
                evidence_digest: ev_digest.clone(),
                unit_tags: Vec::new(),
            };
            check_tag_slot_free(ts, &clean_tag_name, &req.sha, &mut refusals);
            planned_tags.push(PlannedTag {
                name: clean_tag_name.clone(),
                unit: ureq.unit.clone(),
                version: clean_ver.clone(),
                commit: req.sha.clone(),
                message: clean_att.compose(),
                is_repo: false,
            });
            minted_unit_clean_tags.insert(ureq.unit.to_string(), clean_tag_name.clone());
            minted_clean_cores.push((ureq.unit.clone(), *core));
            log_entries.push(LedgerLogEntry::Tag {
                unit: ureq.unit.to_string(),
                version: clean_ver.to_string(),
                commit: req.sha.to_string(),
                tag_oid: None,
                seq: next_seq,
                deploy: deploy_id.clone(),
                stage: AttestStage::Release,
                artifact: Some(ureq.artifact.to_string()),
                input_hash: ureq.input_hash.as_ref().map(Digest::to_string),
                class: Some(*class),
                evidence: ev_digest.as_ref().map(Digest::to_string),
                at: req.now.to_rfc3339(),
                actor: req.actor.to_string(),
            });
            ustate.last_released = Some(LastReleasedRecord {
                version: core.bare_string(),
                tag: clean_tag_name,
                sha: req.sha.to_string(),
                input_hash: ureq.input_hash.as_ref().map(Digest::to_string),
                artifact: Some(ureq.artifact.to_string()),
                evidence: ev_digest.as_ref().map(Digest::to_string),
                seq: next_seq,
                at: req.now.to_rfc3339(),
            });
            ustate.last_attempt = Some(crate::ledger::LastAttemptRecord {
                sha: req.sha.to_string(),
                outcome: "released".to_string(),
                batch: req.batch.clone(),
                at: req.now.to_rfc3339(),
                reason: None,
                seq_or_null: Some(next_seq),
            });
        }
        unit_states.insert(ureq.unit.to_string(), ustate);
    }

    // Repo prerelease tag (always minted, R-PRE-1 / R-BUMP-2).
    let prev_repo_pre = ts.max_prerelease_counter_and_seq(&repo_unit, repo_core, &ref_slug);
    let repo_counter = next_counter(prev_repo_pre, tip_seq, &repo_unit).map_err(|r| vec![r])?;
    let repo_pre_ver = make_minted_prerelease(
        repo_core,
        repo_counter,
        ref_slug,
        req.sha.clone(),
        req.actor.clone(),
        req.now.clone(),
        req.run,
    );
    let repo_pre_tag_name = format_tag(&Tag {
        unit: repo_unit.clone(),
        version: repo_pre_ver.clone(),
    });
    let repo_pre_unit_tags: Vec<String> = minted_unit_pre_tags.values().cloned().collect();
    let repo_pre_att = Attestation {
        unit: repo_unit.clone(),
        version: repo_pre_ver.clone(),
        commit: req.sha.clone(),
        gate: DEFAULT_GATE_ID.to_string(),
        runs: all_gate_runs.clone(),
        actor: req.actor.to_string(),
        tool: req.tool.clone(),
        at: req.now.clone(),
        kind: Some(kind),
        stage: Some(AttestStage::PreRelease),
        seq: Some(next_seq),
        deploy_id: Some(deploy_id.clone()),
        artifact: None,
        input_hash: None,
        class: None,
        evidence_digest: None,
        unit_tags: repo_pre_unit_tags,
    };
    check_tag_slot_free(ts, &repo_pre_tag_name, &req.sha, &mut refusals);
    planned_tags.push(PlannedTag {
        name: repo_pre_tag_name.clone(),
        unit: repo_unit.clone(),
        version: repo_pre_ver.clone(),
        commit: req.sha.clone(),
        message: repo_pre_att.compose(),
        is_repo: true,
    });
    log_entries.push(LedgerLogEntry::Tag {
        unit: repo_unit.to_string(),
        version: repo_pre_ver.to_string(),
        commit: req.sha.to_string(),
        tag_oid: None,
        seq: next_seq,
        deploy: deploy_id.clone(),
        stage: AttestStage::PreRelease,
        artifact: None,
        input_hash: None,
        class: None,
        evidence: None,
        at: req.now.to_rfc3339(),
        actor: req.actor.to_string(),
    });

    let mut github = Vec::new();
    let repo_tag_out = if mint_clean {
        let repo_clean_ver = Version::Clean(repo_core);
        let repo_clean_tag_name = format_tag(&Tag {
            unit: repo_unit.clone(),
            version: repo_clean_ver.clone(),
        });
        let repo_clean_unit_tags: Vec<String> = minted_unit_clean_tags.values().cloned().collect();
        let repo_clean_att = Attestation {
            unit: repo_unit.clone(),
            version: repo_clean_ver.clone(),
            commit: req.sha.clone(),
            gate: DEFAULT_GATE_ID.to_string(),
            runs: all_gate_runs,
            actor: req.actor.to_string(),
            tool: req.tool.clone(),
            at: req.now.clone(),
            kind: Some(kind),
            stage: Some(AttestStage::Release),
            seq: Some(next_seq),
            deploy_id: Some(deploy_id.clone()),
            artifact: None,
            input_hash: None,
            class: None,
            evidence_digest: None,
            unit_tags: repo_clean_unit_tags.clone(),
        };
        check_tag_slot_free(ts, &repo_clean_tag_name, &req.sha, &mut refusals);
        planned_tags.push(PlannedTag {
            name: repo_clean_tag_name.clone(),
            unit: repo_unit.clone(),
            version: repo_clean_ver.clone(),
            commit: req.sha.clone(),
            message: repo_clean_att.compose(),
            is_repo: true,
        });
        log_entries.push(LedgerLogEntry::Tag {
            unit: repo_unit.to_string(),
            version: repo_clean_ver.to_string(),
            commit: req.sha.to_string(),
            tag_oid: None,
            seq: next_seq,
            deploy: deploy_id.clone(),
            stage: AttestStage::Release,
            artifact: None,
            input_hash: None,
            class: None,
            evidence: None,
            at: req.now.to_rfc3339(),
            actor: req.actor.to_string(),
        });
        let mut rstate = ledger
            .units
            .get(UnitName::REPO_STR)
            .cloned()
            .unwrap_or_else(|| UnitLedgerState::empty(&repo_unit));
        rstate.last_released = Some(LastReleasedRecord {
            version: repo_core.bare_string(),
            tag: repo_clean_tag_name.clone(),
            sha: req.sha.to_string(),
            input_hash: None,
            artifact: None,
            evidence: None,
            seq: next_seq,
            at: req.now.to_rfc3339(),
        });
        unit_states.insert(UnitName::REPO_STR.to_string(), rstate);

        // GH latest pointer ONLY on the repo clean release (never on prerelease or unit tags).
        github.push(GhReleaseSpec {
            tag_name: repo_clean_tag_name.clone(),
            name: repo_clean_tag_name.clone(),
            body: format!(
                "Deploy `{deploy_id}` ({kind}) at `{}`\n\nUnit tags:\n{}",
                req.sha,
                repo_clean_unit_tags
                    .iter()
                    .map(|t| format!("- `{t}`"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            prerelease: false,
            make_latest: req.latest,
            commit: req.sha.clone(),
        });
        Some(repo_clean_tag_name)
    } else {
        // Feature / pre-release-only GH release: ALWAYS prerelease=true, make_latest=false (R-ORD-4).
        github.push(GhReleaseSpec {
            tag_name: repo_pre_tag_name.clone(),
            name: repo_pre_tag_name.clone(),
            body: format!("Prerelease `{deploy_id}` ({kind}) at `{}`", req.sha),
            prerelease: true,
            make_latest: false,
            commit: req.sha.clone(),
        });
        Some(repo_pre_tag_name.clone())
    };

    if !refusals.is_empty() {
        return Err(refusals);
    }

    let version_file_updates = plan_version_file_updates(&req.enrollment, &minted_clean_cores);
    let mut log_appends = BTreeMap::new();
    log_appends.insert(log_path, log_entries);
    let ledger_delta = LedgerDelta {
        new_deploy_seq: Some(next_seq),
        unit_states,
        log_appends,
        evidence_files,
    };

    let mut combined_unit_tags = already_released.clone();
    combined_unit_tags.extend(minted_unit_clean_tags);

    Ok(TxPlan::Mint(Box::new(MintPlan {
        tags: planned_tags,
        repo_tag: repo_tag_out,
        unit_tags: combined_unit_tags,
        prerelease_tags: minted_unit_pre_tags,
        skipped_unchanged,
        already_released,
        version_file_updates,
        ledger_delta,
        seq: next_seq,
        deploy_id,
        kind,
        expected_ledger_tip: ledger_tip.map(str::to_string),
        github,
    })))
}

/// Promote an existing minted repo prerelease tag to clean tags (R-PRE-7).
fn plan_promote(
    ts: &TagState,
    ledger: &LedgerState,
    ledger_tip: Option<&str>,
    facts: &Facts,
    req: &ReleaseRequest,
    from_tag: &str,
) -> Result<TxPlan, Vec<Refusal>> {
    let mut refusals = Vec::new();
    let parsed_from = match parse_tag(from_tag) {
        Ok(t) if t.unit.is_repo() && !t.is_clean() => t,
        _ => {
            return Err(vec![Refusal::PromoteSourceInvalid {
                tag: from_tag.to_string(),
                reason: "source must be a repo prerelease tag (repo/v0.x.y-dev.N+...)".to_string(),
            }]);
        }
    };
    let Some(repo_pre_tag) = ts.get_tag(from_tag) else {
        return Err(vec![Refusal::PromoteSourceInvalid {
            tag: from_tag.to_string(),
            reason: "prerelease tag not found or unattested".to_string(),
        }]);
    };
    let TagAttestation::Attested(repo_pre_att) = &repo_pre_tag.att else {
        return Err(vec![Refusal::PromoteSourceInvalid {
            tag: from_tag.to_string(),
            reason: "prerelease tag lacks release-attestation:v1".to_string(),
        }]);
    };

    let commit = repo_pre_tag.commit.clone();
    match facts.sha_on_main {
        Some(true) => {}
        Some(false) => refusals.push(Refusal::NotOnMain {
            sha: commit.to_string(),
        }),
        None => refusals.push(Refusal::NotOnMainUnprovable {
            sha: commit.to_string(),
        }),
    }

    let kind = repo_pre_att.kind.unwrap_or(DeployKind::Standard);
    let repo_unit = UnitName::repo();
    let last_clean_repo = ts.last_clean(&repo_unit).map(|(c, _)| c);
    let expected_repo_core = match repo_bump(last_clean_repo, kind) {
        Ok(c) => c,
        Err(r) => {
            refusals.push(r);
            return Err(refusals);
        }
    };
    let target_repo_core = parsed_from.version.core();
    if target_repo_core != expected_repo_core {
        // Idempotent noop check: maybe already promoted at the same commit.
        let repo_clean_name = format_tag(&Tag {
            unit: repo_unit.clone(),
            version: Version::Clean(target_repo_core),
        });
        if ts.has_tag_at_commit(&repo_clean_name, &commit) {
            return Ok(TxPlan::Noop {
                kind,
                repo_tag: Some(repo_clean_name),
                unit_tags: BTreeMap::new(),
                prerelease_tags: BTreeMap::new(),
                skipped_unchanged: Vec::new(),
                github: Vec::new(),
            });
        }
        refusals.push(Refusal::NotExactlyNext {
            unit: UnitName::REPO_STR.to_string(),
            requested: Some(target_repo_core.to_string()),
            expected: expected_repo_core.to_string(),
        });
    }

    let tip_seq = ledger.deploy_seq.max(ts.max_seq());
    let next_seq = tip_seq + 1;
    let deploy_id = repo_pre_att
        .deploy_id
        .clone()
        .unwrap_or_else(|| compute_deploy_id(kind, &commit, &BTreeMap::new()));
    let log_path = format!("log/{}.jsonl", req.now.to_year_month());

    let mut planned_tags = Vec::new();
    let mut unit_clean_tags = BTreeMap::new();
    let mut minted_clean_cores = Vec::new();
    let mut log_entries = Vec::new();
    let mut unit_states = BTreeMap::new();

    for unit_pre_name in &repo_pre_att.unit_tags {
        let parsed_u = match parse_tag(unit_pre_name) {
            Ok(t) if !t.unit.is_repo() && !t.is_clean() => t,
            _ => {
                refusals.push(Refusal::PromoteSourceInvalid {
                    tag: from_tag.to_string(),
                    reason: format!(
                        "listed unit tag '{unit_pre_name}' is not a valid unit prerelease"
                    ),
                });
                continue;
            }
        };
        let Some(u_pre_tag) = ts.get_tag(unit_pre_name) else {
            refusals.push(Refusal::PromoteSourceInvalid {
                tag: from_tag.to_string(),
                reason: format!("listed unit tag '{unit_pre_name}' missing or unattested"),
            });
            continue;
        };
        if u_pre_tag.commit != commit {
            refusals.push(Refusal::PromoteSourceInvalid {
                tag: from_tag.to_string(),
                reason: format!("listed unit tag '{unit_pre_name}' points at another commit"),
            });
            continue;
        }
        let TagAttestation::Attested(u_att) = &u_pre_tag.att else {
            refusals.push(Refusal::PromoteSourceInvalid {
                tag: from_tag.to_string(),
                reason: format!("listed unit tag '{unit_pre_name}' unattested"),
            });
            continue;
        };
        let class = u_att.class.unwrap_or(ChangeClass::Fix);
        let lc = ts.last_clean(&parsed_u.unit).map(|(c, _)| c);
        let expected_u_core = match next_version(lc, class, &parsed_u.unit) {
            Ok(c) => c,
            Err(r) => {
                refusals.push(r);
                continue;
            }
        };
        let target_u_core = parsed_u.version.core();
        if target_u_core != expected_u_core {
            refusals.push(Refusal::NotExactlyNext {
                unit: parsed_u.unit.to_string(),
                requested: Some(target_u_core.to_string()),
                expected: expected_u_core.to_string(),
            });
            continue;
        }
        let clean_ver = Version::Clean(target_u_core);
        let clean_name = format_tag(&Tag {
            unit: parsed_u.unit.clone(),
            version: clean_ver.clone(),
        });
        check_tag_slot_free(ts, &clean_name, &commit, &mut refusals);
        let clean_att = Attestation {
            unit: parsed_u.unit.clone(),
            version: clean_ver.clone(),
            commit: commit.clone(),
            gate: u_att.gate.clone(),
            runs: u_att.runs.clone(),
            actor: req.actor.to_string(),
            tool: req.tool.clone(),
            at: req.now.clone(),
            kind: Some(kind),
            stage: Some(AttestStage::Release),
            seq: Some(next_seq),
            deploy_id: Some(deploy_id.clone()),
            artifact: u_att.artifact.clone(),
            input_hash: u_att.input_hash.clone(),
            class: Some(class),
            evidence_digest: u_att.evidence_digest.clone(),
            unit_tags: Vec::new(),
        };
        planned_tags.push(PlannedTag {
            name: clean_name.clone(),
            unit: parsed_u.unit.clone(),
            version: clean_ver.clone(),
            commit: commit.clone(),
            message: clean_att.compose(),
            is_repo: false,
        });
        unit_clean_tags.insert(parsed_u.unit.to_string(), clean_name.clone());
        minted_clean_cores.push((parsed_u.unit.clone(), target_u_core));
        log_entries.push(LedgerLogEntry::Tag {
            unit: parsed_u.unit.to_string(),
            version: clean_ver.to_string(),
            commit: commit.to_string(),
            tag_oid: None,
            seq: next_seq,
            deploy: deploy_id.clone(),
            stage: AttestStage::Release,
            artifact: u_att.artifact.as_ref().map(Digest::to_string),
            input_hash: u_att.input_hash.as_ref().map(Digest::to_string),
            class: Some(class),
            evidence: u_att.evidence_digest.as_ref().map(Digest::to_string),
            at: req.now.to_rfc3339(),
            actor: req.actor.to_string(),
        });
        let mut ustate = ledger
            .units
            .get(parsed_u.unit.as_str())
            .cloned()
            .unwrap_or_else(|| UnitLedgerState::empty(&parsed_u.unit));
        ustate.last_released = Some(LastReleasedRecord {
            version: target_u_core.bare_string(),
            tag: clean_name,
            sha: commit.to_string(),
            input_hash: u_att.input_hash.as_ref().map(Digest::to_string),
            artifact: u_att.artifact.as_ref().map(Digest::to_string),
            evidence: u_att.evidence_digest.as_ref().map(Digest::to_string),
            seq: next_seq,
            at: req.now.to_rfc3339(),
        });
        unit_states.insert(parsed_u.unit.to_string(), ustate);
    }

    if !refusals.is_empty() {
        return Err(refusals);
    }

    let repo_clean_ver = Version::Clean(target_repo_core);
    let repo_clean_name = format_tag(&Tag {
        unit: repo_unit.clone(),
        version: repo_clean_ver.clone(),
    });
    check_tag_slot_free(ts, &repo_clean_name, &commit, &mut refusals);
    if !refusals.is_empty() {
        return Err(refusals);
    }
    let clean_tag_list: Vec<String> = unit_clean_tags.values().cloned().collect();
    let repo_clean_att = Attestation {
        unit: repo_unit.clone(),
        version: repo_clean_ver.clone(),
        commit: commit.clone(),
        gate: repo_pre_att.gate.clone(),
        runs: repo_pre_att.runs.clone(),
        actor: req.actor.to_string(),
        tool: req.tool.clone(),
        at: req.now.clone(),
        kind: Some(kind),
        stage: Some(AttestStage::Release),
        seq: Some(next_seq),
        deploy_id: Some(deploy_id.clone()),
        artifact: None,
        input_hash: None,
        class: None,
        evidence_digest: None,
        unit_tags: clean_tag_list,
    };
    planned_tags.push(PlannedTag {
        name: repo_clean_name.clone(),
        unit: repo_unit.clone(),
        version: repo_clean_ver.clone(),
        commit: commit.clone(),
        message: repo_clean_att.compose(),
        is_repo: true,
    });
    log_entries.push(LedgerLogEntry::Tag {
        unit: repo_unit.to_string(),
        version: repo_clean_ver.to_string(),
        commit: commit.to_string(),
        tag_oid: None,
        seq: next_seq,
        deploy: deploy_id.clone(),
        stage: AttestStage::Release,
        artifact: None,
        input_hash: None,
        class: None,
        evidence: None,
        at: req.now.to_rfc3339(),
        actor: req.actor.to_string(),
    });
    let mut rstate = ledger
        .units
        .get(UnitName::REPO_STR)
        .cloned()
        .unwrap_or_else(|| UnitLedgerState::empty(&repo_unit));
    rstate.last_released = Some(LastReleasedRecord {
        version: target_repo_core.bare_string(),
        tag: repo_clean_name.clone(),
        sha: commit.to_string(),
        input_hash: None,
        artifact: None,
        evidence: None,
        seq: next_seq,
        at: req.now.to_rfc3339(),
    });
    unit_states.insert(UnitName::REPO_STR.to_string(), rstate);

    let mut log_appends = BTreeMap::new();
    log_appends.insert(log_path, log_entries);
    let ledger_delta = LedgerDelta {
        new_deploy_seq: Some(next_seq),
        unit_states,
        log_appends,
        evidence_files: BTreeMap::new(),
    };
    let version_file_updates = plan_version_file_updates(&req.enrollment, &minted_clean_cores);
    let github = vec![GhReleaseSpec {
        tag_name: repo_clean_name.clone(),
        name: repo_clean_name.clone(),
        body: format!("Promoted from `{from_tag}` at `{commit}`"),
        prerelease: false,
        make_latest: req.latest,
        commit: commit.clone(),
    }];

    Ok(TxPlan::Mint(Box::new(MintPlan {
        tags: planned_tags,
        repo_tag: Some(repo_clean_name),
        unit_tags: unit_clean_tags,
        prerelease_tags: BTreeMap::new(),
        skipped_unchanged: Vec::new(),
        already_released: BTreeMap::new(),
        version_file_updates,
        ledger_delta,
        seq: next_seq,
        deploy_id,
        kind,
        expected_ledger_tip: ledger_tip.map(str::to_string),
        github,
    })))
}

fn check_tag_slot_free(ts: &TagState, tag_name: &str, commit: &Sha, refusals: &mut Vec<Refusal>) {
    if let Some(existing_sha) = ts.raw_commit(tag_name) {
        if existing_sha != commit {
            refusals.push(Refusal::TagTaken {
                name: tag_name.to_string(),
                at: existing_sha.to_string(),
            });
        }
    }
}
