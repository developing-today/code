//! Release ledger (`refs/fleet/ledger`, D4), JSONL mirror format (R-ATT-2),
//! disagreement audit report, state rebuild (R-PRE-6), and `deploy-records/v1`
//! emitter matching M1's contract verbatim.
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::attest::{AttestStage, Evidence};
use crate::bump::ChangeClass;
use crate::grammar::{Digest, Sha, UnitName, UtcStamp};
use crate::plan::TagState;

pub const LEDGER_SCHEMA: &str = "fleet-ledger/v1";
pub const LEDGER_META_SCHEMA: &str = "fleet-ledger-meta/v1";
pub const LEDGER_STATE_SCHEMA: &str = "fleet-ledger-state/v1";
pub const DEPLOY_RECORDS_SCHEMA: &str = "deploy-records/v1";
pub const DEFAULT_LEDGER_REF: &str = "refs/fleet/ledger";

/// `_meta.json` inside `refs/fleet/ledger`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerMeta {
    pub schema: String,
    pub deploy_seq: u64,
}

impl LedgerMeta {
    pub fn new(deploy_seq: u64) -> Self {
        Self {
            schema: LEDGER_META_SCHEMA.to_string(),
            deploy_seq,
        }
    }
}

/// Last released snapshot stored in `state/<unit>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastReleasedRecord {
    pub version: String,
    pub tag: String,
    pub sha: String,
    #[serde(default)]
    pub input_hash: Option<String>,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub evidence: Option<String>,
    pub seq: u64,
    pub at: String,
}

/// Last attempt snapshot stored in `state/<unit>.json` (feeds carry-forward).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastAttemptRecord {
    pub sha: String,
    /// `released | failed | skipped`
    pub outcome: String,
    #[serde(default)]
    pub batch: Option<String>,
    pub at: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub seq_or_null: Option<u64>,
}

/// Per-unit state file `state/<unit>.json` in `refs/fleet/ledger`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitLedgerState {
    pub schema: String,
    pub unit: String,
    #[serde(default)]
    pub last_released: Option<LastReleasedRecord>,
    #[serde(default)]
    pub last_attempt: Option<LastAttemptRecord>,
}

impl UnitLedgerState {
    pub fn empty(unit: &UnitName) -> Self {
        Self {
            schema: LEDGER_STATE_SCHEMA.to_string(),
            unit: unit.to_string(),
            last_released: None,
            last_attempt: None,
        }
    }
}

/// Append-only JSONL entry written to `log/<YYYY>-<MM>.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LedgerLogEntry {
    Tag {
        unit: String,
        version: String,
        commit: String,
        #[serde(default)]
        tag_oid: Option<String>,
        seq: u64,
        deploy: String,
        stage: AttestStage,
        #[serde(default)]
        artifact: Option<String>,
        #[serde(default)]
        input_hash: Option<String>,
        #[serde(default)]
        class: Option<ChangeClass>,
        #[serde(default)]
        evidence: Option<String>,
        at: String,
        actor: String,
    },
    Attempt {
        unit: String,
        sha: String,
        outcome: String,
        #[serde(default)]
        batch: Option<String>,
        #[serde(default)]
        reason: Option<String>,
        at: String,
    },
}

impl LedgerLogEntry {
    pub fn tag_triple(&self) -> Option<(String, String, String)> {
        match self {
            Self::Tag {
                unit,
                version,
                commit,
                ..
            } => Some((unit.clone(), version.clone(), commit.clone())),
            Self::Attempt { .. } => None,
        }
    }

    pub fn to_jsonl_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn parse_jsonl_line(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line)
    }
}

/// In-memory representation of the `refs/fleet/ledger` tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerState {
    pub deploy_seq: u64,
    pub units: BTreeMap<String, UnitLedgerState>,
    /// Partitioned JSONL log files: `log/YYYY-MM.jsonl` -> entries.
    pub logs: BTreeMap<String, Vec<LedgerLogEntry>>,
    /// Immutable evidence blobs: `evidence/<unit>/<sha12>-<deploy>.json` -> canonical JSON.
    pub evidence: BTreeMap<String, String>,
}

impl LedgerState {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn all_log_entries(&self) -> Vec<&LedgerLogEntry> {
        self.logs.values().flat_map(|v| v.iter()).collect()
    }

    /// Reconstruct `LedgerState` from a map of `path -> utf8 content` representing
    /// the tree of `refs/fleet/ledger`.
    pub fn from_tree(files: &BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let mut state = Self::empty();
        if let Some(bytes) = files.get("state/_meta.json") {
            let meta: LedgerMeta = serde_json::from_slice(bytes)
                .map_err(|e| format!("invalid state/_meta.json: {e}"))?;
            if meta.schema != LEDGER_META_SCHEMA {
                return Err(format!("unexpected meta schema '{}'", meta.schema));
            }
            state.deploy_seq = meta.deploy_seq;
        }
        for (path, bytes) in files {
            if let Some(rest) = path.strip_prefix("state/") {
                if rest == "_meta.json" {
                    continue;
                }
                let Some(expected_unit) = rest.strip_suffix(".json") else {
                    continue;
                };
                let unit_state: UnitLedgerState =
                    serde_json::from_slice(bytes).map_err(|e| format!("invalid {path}: {e}"))?;
                if unit_state.schema != LEDGER_STATE_SCHEMA {
                    return Err(format!(
                        "unexpected state schema '{}' in {path}",
                        unit_state.schema
                    ));
                }
                if unit_state.unit != expected_unit {
                    return Err(format!(
                        "state file {path} declares unit '{}' (expected '{expected_unit}')",
                        unit_state.unit
                    ));
                }
                state.units.insert(unit_state.unit.clone(), unit_state);
            } else if path.starts_with("log/") && path.ends_with(".jsonl") {
                let text =
                    std::str::from_utf8(bytes).map_err(|e| format!("non-utf8 {path}: {e}"))?;
                let mut entries = Vec::new();
                for (idx, line) in text.lines().enumerate() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let entry = LedgerLogEntry::parse_jsonl_line(trimmed)
                        .map_err(|e| format!("invalid {path} line {}: {e}", idx + 1))?;
                    entries.push(entry);
                }
                state.logs.insert(path.clone(), entries);
            } else if path.starts_with("evidence/") && path.ends_with(".json") {
                let text =
                    std::str::from_utf8(bytes).map_err(|e| format!("non-utf8 {path}: {e}"))?;
                state.evidence.insert(path.clone(), text.to_string());
            }
        }
        Ok(state)
    }

    /// Apply a [`LedgerDelta`] purely and return the updated state.
    pub fn apply_delta(&self, delta: &LedgerDelta) -> Result<Self, String> {
        let mut next = self.clone();
        if let Some(seq) = delta.new_deploy_seq {
            if seq < next.deploy_seq {
                return Err(format!(
                    "refusing to decrease deploy_seq from {} to {seq}",
                    next.deploy_seq
                ));
            }
            next.deploy_seq = seq;
        }
        for (unit, ustate) in &delta.unit_states {
            if ustate.schema != LEDGER_STATE_SCHEMA {
                return Err(format!(
                    "unexpected state schema '{}' for unit '{unit}'",
                    ustate.schema
                ));
            }
            if ustate.unit != *unit {
                return Err(format!(
                    "delta unit key '{unit}' does not match unit state '{}'",
                    ustate.unit
                ));
            }
            next.units.insert(unit.clone(), ustate.clone());
        }
        for (path, new_entries) in &delta.log_appends {
            next.logs
                .entry(path.clone())
                .or_default()
                .extend(new_entries.iter().cloned());
        }
        for (path, body) in &delta.evidence_files {
            if let Some(existing) = next.evidence.get(path) {
                if existing != body {
                    return Err(format!(
                        "refusing to overwrite immutable evidence blob '{path}' with differing content"
                    ));
                }
            } else {
                next.evidence.insert(path.clone(), body.clone());
            }
        }
        Ok(next)
    }

    /// Record a failed/skipped attempt (does NOT bump `deploy_seq`, per design §3.4).
    pub fn delta_for_attempt(
        &self,
        unit: &UnitName,
        sha: &Sha,
        outcome: &str,
        batch: Option<String>,
        reason: Option<String>,
        at: &UtcStamp,
    ) -> LedgerDelta {
        let mut ustate = self
            .units
            .get(unit.as_str())
            .cloned()
            .unwrap_or_else(|| UnitLedgerState::empty(unit));
        let at_rfc = at.to_rfc3339();
        ustate.last_attempt = Some(LastAttemptRecord {
            sha: sha.to_string(),
            outcome: outcome.to_string(),
            batch: batch.clone(),
            at: at_rfc.clone(),
            reason: reason.clone(),
            seq_or_null: None,
        });
        let log_path = format!("log/{}.jsonl", at.to_year_month());
        let entry = LedgerLogEntry::Attempt {
            unit: unit.to_string(),
            sha: sha.to_string(),
            outcome: outcome.to_string(),
            batch,
            reason,
            at: at_rfc,
        };
        let mut unit_states = BTreeMap::new();
        unit_states.insert(unit.to_string(), ustate);
        let mut log_appends = BTreeMap::new();
        log_appends.insert(log_path, vec![entry]);
        LedgerDelta {
            new_deploy_seq: None,
            unit_states,
            log_appends,
            evidence_files: BTreeMap::new(),
        }
    }

    /// Reconstruct `deploy_seq` and `state/*` from tags (authoritative) plus
    /// existing `log/` entries (for `last_attempt`), per R-PRE-6.
    pub fn rebuild_from_tags(&self, tags: &TagState) -> (LedgerState, LedgerDelta) {
        let mut max_seq = tags.max_seq();
        for entry in self.all_log_entries() {
            if let LedgerLogEntry::Tag { seq, .. } = entry {
                if *seq > max_seq {
                    max_seq = *seq;
                }
            }
        }
        let mut rebuilt = LedgerState {
            deploy_seq: max_seq,
            units: BTreeMap::new(),
            logs: self.logs.clone(),
            evidence: self.evidence.clone(),
        };

        // Restore last_attempt from log entries in order.
        for entry in self.all_log_entries() {
            if let LedgerLogEntry::Attempt {
                unit,
                sha,
                outcome,
                batch,
                reason,
                at,
            } = entry
            {
                let u = rebuilt
                    .units
                    .entry(unit.clone())
                    .or_insert_with(|| UnitLedgerState {
                        schema: LEDGER_STATE_SCHEMA.to_string(),
                        unit: unit.clone(),
                        last_released: None,
                        last_attempt: None,
                    });
                u.last_attempt = Some(LastAttemptRecord {
                    sha: sha.clone(),
                    outcome: outcome.clone(),
                    batch: batch.clone(),
                    at: at.clone(),
                    reason: reason.clone(),
                    seq_or_null: None,
                });
            }
        }

        // Tags are authoritative for last_released (R-ATT-2).
        for (unit, core, tagged) in tags.all_last_clean() {
            let u = rebuilt
                .units
                .entry(unit.to_string())
                .or_insert_with(|| UnitLedgerState::empty(&unit));
            let (input_hash, artifact, evidence, seq, at) = match &tagged.att {
                crate::plan::TagAttestation::Attested(att) => (
                    att.input_hash.as_ref().map(Digest::to_string),
                    att.artifact.as_ref().map(Digest::to_string),
                    att.evidence_digest.as_ref().map(Digest::to_string),
                    att.seq.unwrap_or(0),
                    att.at.to_rfc3339(),
                ),
                crate::plan::TagAttestation::Grandfathered => {
                    (None, None, None, 0, "1970-01-01T00:00:00Z".to_string())
                }
            };
            u.last_released = Some(LastReleasedRecord {
                version: core.bare_string(),
                tag: format!("{}/v{}", unit.as_str(), core.bare_string()),
                sha: tagged.commit.to_string(),
                input_hash,
                artifact,
                evidence,
                seq,
                at,
            });
        }

        let delta = LedgerDelta {
            new_deploy_seq: Some(rebuilt.deploy_seq),
            unit_states: rebuilt.units.clone(),
            log_appends: BTreeMap::new(),
            evidence_files: BTreeMap::new(),
        };
        (rebuilt, delta)
    }

    /// Encode the delta into relative tree file updates (`path -> bytes`) for `GitCli`.
    pub fn render_delta_files(
        &self,
        delta: &LedgerDelta,
    ) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let mut files = BTreeMap::new();
        files.insert(
            "ledger.schema".to_string(),
            format!("{LEDGER_SCHEMA}\n").into_bytes(),
        );
        let meta_seq = delta.new_deploy_seq.unwrap_or(self.deploy_seq);
        let meta_json = serde_json::to_string_pretty(&LedgerMeta::new(meta_seq))
            .map_err(|e| format!("serialize _meta.json: {e}"))?;
        files.insert(
            "state/_meta.json".to_string(),
            format!("{meta_json}\n").into_bytes(),
        );
        for (unit, ustate) in &delta.unit_states {
            if ustate.schema != LEDGER_STATE_SCHEMA {
                return Err(format!(
                    "unexpected state schema '{}' for unit '{unit}'",
                    ustate.schema
                ));
            }
            if ustate.unit != *unit {
                return Err(format!(
                    "delta unit key '{unit}' does not match unit state '{}'",
                    ustate.unit
                ));
            }
            let json = serde_json::to_string_pretty(ustate)
                .map_err(|e| format!("serialize state/{unit}.json: {e}"))?;
            files.insert(
                format!("state/{unit}.json"),
                format!("{json}\n").into_bytes(),
            );
        }
        for (path, appends) in &delta.log_appends {
            let mut lines: Vec<String> = self
                .logs
                .get(path)
                .map(|existing| {
                    existing
                        .iter()
                        .filter_map(|e| e.to_jsonl_line().ok())
                        .collect()
                })
                .unwrap_or_default();
            for entry in appends {
                lines.push(
                    entry
                        .to_jsonl_line()
                        .map_err(|e| format!("serialize log line: {e}"))?,
                );
            }
            let mut content = lines.join("\n");
            if !content.is_empty() {
                content.push('\n');
            }
            files.insert(path.clone(), content.into_bytes());
        }
        for (path, body) in &delta.evidence_files {
            if let Some(existing) = self.evidence.get(path) {
                if existing != body {
                    return Err(format!(
                        "refusing to overwrite immutable evidence blob '{path}' with differing content"
                    ));
                }
            }
            files.insert(path.clone(), body.as_bytes().to_vec());
        }
        Ok(files)
    }

    /// Build the canonical immutable path for an evidence JSON blob.
    pub fn evidence_path(unit: &UnitName, sha: &Sha, deploy_id: &str) -> String {
        format!(
            "evidence/{}/{}-{}.json",
            unit.as_str(),
            sha.short(12),
            deploy_id
        )
    }

    /// Store canonical evidence JSON helper.
    pub fn render_evidence_blob(ev: &Evidence) -> Result<String, String> {
        ev.canonical_json().map_err(|e| e.to_string())
    }
}

/// Pure delta describing one atomic ledger update.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerDelta {
    pub new_deploy_seq: Option<u64>,
    pub unit_states: BTreeMap<String, UnitLedgerState>,
    pub log_appends: BTreeMap<String, Vec<LedgerLogEntry>>,
    pub evidence_files: BTreeMap<String, String>,
}

/// Disagreement between tags (authoritative) and ledger (R-ATT-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerDiagnostic {
    pub code: String,
    pub unit: Option<String>,
    pub detail: String,
}

/// Result of auditing ledger against authoritative tag state (R-ATT-2, R-CON-2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReport {
    pub ok: bool,
    pub tag_count: usize,
    pub ledger_tag_count: usize,
    pub disagreements: Vec<LedgerDiagnostic>,
}

/// Compare attested tags against ledger `log/` entries and `state/` cache (R-ATT-2).
///
/// Tag is authoritative; every disagreement is reported explicitly.
pub fn audit_ledger(tags: &TagState, ledger: &LedgerState) -> AuditReport {
    let mut tag_triples: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut ledger_triples: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut tag_count = 0usize;
    let mut ledger_tag_count = 0usize;
    let mut disagreements = Vec::new();

    for (unit, version, tagged) in tags.all_attested_tags() {
        // Grandfathered pre-ledger tags are allowed to be absent from the ledger log.
        if matches!(tagged.att, crate::plan::TagAttestation::Grandfathered) {
            continue;
        }
        tag_count += 1;
        let key = (
            unit.to_string(),
            version.to_string(),
            tagged.commit.to_string(),
        );
        *tag_triples.entry(key).or_insert(0) += 1;
    }

    for entry in ledger.all_log_entries() {
        if let Some(key) = entry.tag_triple() {
            ledger_tag_count += 1;
            *ledger_triples.entry(key).or_insert(0) += 1;
        }
    }

    let all_keys: BTreeSet<(String, String, String)> = tag_triples
        .keys()
        .chain(ledger_triples.keys())
        .cloned()
        .collect();

    for key in all_keys {
        let tc = tag_triples.get(&key).copied().unwrap_or(0);
        let lc = ledger_triples.get(&key).copied().unwrap_or(0);
        if tc > lc {
            disagreements.push(LedgerDiagnostic {
                code: "tag-missing-from-ledger".to_string(),
                unit: Some(key.0.clone()),
                detail: format!(
                    "attested tag {}/v{} at {} appears {tc}x in tags vs {lc}x in ledger",
                    key.0, key.1, key.2
                ),
            });
        } else if lc > tc {
            disagreements.push(LedgerDiagnostic {
                code: "ledger-entry-without-tag".to_string(),
                unit: Some(key.0.clone()),
                detail: format!(
                    "ledger tag entry {}/v{} at {} appears {lc}x in ledger vs {tc}x in tags",
                    key.0, key.1, key.2
                ),
            });
        }
    }

    // Verify repo tag annotations reference existing unit tags at the same commit (R-CON-2).
    for (unit, version, tagged) in tags.all_attested_tags() {
        if unit.is_repo() {
            if let crate::plan::TagAttestation::Attested(att) = &tagged.att {
                for ref_tag in &att.unit_tags {
                    if !tags.has_tag_at_commit(ref_tag, &tagged.commit) {
                        disagreements.push(LedgerDiagnostic {
                            code: "repo-tag-dangling-unit-tag".to_string(),
                            unit: Some(unit.to_string()),
                            detail: format!(
                                "repo/v{version} at {} lists unit tag '{ref_tag}' which is missing or at another commit",
                                tagged.commit
                            ),
                        });
                    }
                }
            }
        }
    }

    // Verify state cache `last_released` agrees with tags (tag wins).
    for (unit, core, tagged) in tags.all_last_clean() {
        let expected_tag = format!("{}/v{}", unit.as_str(), core.bare_string());
        if let Some(ustate) = ledger.units.get(unit.as_str()) {
            match &ustate.last_released {
                Some(lr) if lr.tag == expected_tag && lr.sha == tagged.commit.as_str() => {}
                Some(lr) => disagreements.push(LedgerDiagnostic {
                    code: "ledger-tag-disagreement".to_string(),
                    unit: Some(unit.to_string()),
                    detail: format!(
                        "tag wins: tags say {expected_tag}@{} while ledger state says {}@{}",
                        tagged.commit, lr.tag, lr.sha
                    ),
                }),
                None => {
                    if !matches!(tagged.att, crate::plan::TagAttestation::Grandfathered) {
                        disagreements.push(LedgerDiagnostic {
                            code: "ledger-tag-disagreement".to_string(),
                            unit: Some(unit.to_string()),
                            detail: format!(
                                "tag wins: tags say {expected_tag}@{} while ledger state has no last_released",
                                tagged.commit
                            ),
                        });
                    }
                }
            }
        }
    }

    AuditReport {
        ok: disagreements.is_empty(),
        tag_count,
        ledger_tag_count,
        disagreements,
    }
}

// ---------------------------------------------------------------------------
// M1 contract emitter: `deploy-records/v1`
// ---------------------------------------------------------------------------

/// `deploy-records/v1` last_released object (exact M1 SCOPE contract).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployRecordLastReleased {
    pub sha: String,
    pub input_hash: Option<String>,
    pub tag: String,
    pub at: String,
}

/// `deploy-records/v1` last_attempt object (exact M1 SCOPE contract).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployRecordLastAttempt {
    pub sha: String,
    pub outcome: String,
    #[serde(default)]
    pub batch: Option<String>,
    pub at: String,
}

/// Per-unit entry inside `deploy-records/v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployRecordUnit {
    #[serde(default)]
    pub last_released: Option<DeployRecordLastReleased>,
    #[serde(default)]
    pub last_attempt: Option<DeployRecordLastAttempt>,
}

/// Full `deploy-records/v1` document emitted by `fleet release records`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployRecords {
    pub schema: String,
    pub ledger_tip: Option<String>,
    pub generated_at: String,
    pub units: BTreeMap<String, DeployRecordUnit>,
    #[serde(default)]
    pub diagnostics: Vec<LedgerDiagnostic>,
}

/// Emit `deploy-records/v1` from authoritative `TagState` + optional `LedgerState`.
///
/// Tags ALWAYS win for `last_released`; disagreements are reported in `diagnostics`.
/// `last_attempt` comes from the ledger cache when available.
pub fn build_deploy_records(
    tags: &TagState,
    ledger: Option<&LedgerState>,
    ledger_tip: Option<String>,
    generated_at: &UtcStamp,
    unit_filter: Option<&BTreeSet<UnitName>>,
) -> DeployRecords {
    let mut units: BTreeMap<String, DeployRecordUnit> = BTreeMap::new();
    let mut diagnostics: Vec<LedgerDiagnostic> = Vec::new();

    for (unit, core, tagged) in tags.all_last_clean() {
        if let Some(filter) = unit_filter {
            if !filter.contains(&unit) {
                continue;
            }
        }
        let tag_name = format!("{}/v{}", unit.as_str(), core.bare_string());
        let (input_hash, at) = match &tagged.att {
            crate::plan::TagAttestation::Attested(att) => (
                att.input_hash.as_ref().map(Digest::to_string),
                att.at.to_rfc3339(),
            ),
            crate::plan::TagAttestation::Grandfathered => {
                (None, "1970-01-01T00:00:00Z".to_string())
            }
        };
        if let Some(l) = ledger {
            if let Some(ustate) = l.units.get(unit.as_str()) {
                if let Some(lr) = &ustate.last_released {
                    if lr.tag != tag_name || lr.sha != tagged.commit.as_str() {
                        diagnostics.push(LedgerDiagnostic {
                            code: "ledger-tag-disagreement".to_string(),
                            unit: Some(unit.to_string()),
                            detail: format!(
                                "tag wins: tags say {tag_name}@{} while ledger says {}@{}",
                                tagged.commit, lr.tag, lr.sha
                            ),
                        });
                    }
                }
            }
        }
        let entry = units.entry(unit.to_string()).or_insert(DeployRecordUnit {
            last_released: None,
            last_attempt: None,
        });
        entry.last_released = Some(DeployRecordLastReleased {
            sha: tagged.commit.to_string(),
            input_hash,
            tag: tag_name,
            at,
        });
    }

    if let Some(l) = ledger {
        for (unit_name, ustate) in &l.units {
            if let Some(filter) = unit_filter {
                if let Ok(u) = UnitName::new(unit_name) {
                    if !filter.contains(&u) {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            if let Some(att) = &ustate.last_attempt {
                let entry = units.entry(unit_name.clone()).or_insert(DeployRecordUnit {
                    last_released: None,
                    last_attempt: None,
                });
                entry.last_attempt = Some(DeployRecordLastAttempt {
                    sha: att.sha.clone(),
                    outcome: att.outcome.clone(),
                    batch: att.batch.clone(),
                    at: att.at.clone(),
                });
            }
        }
    }

    DeployRecords {
        schema: DEPLOY_RECORDS_SCHEMA.to_string(),
        ledger_tip,
        generated_at: generated_at.to_rfc3339(),
        units,
        diagnostics,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn from_tree_rejects_unit_schema_and_filename_mismatch() {
        let mut files = BTreeMap::new();
        files.insert(
            "state/_meta.json".to_string(),
            serde_json::to_vec(&LedgerMeta::new(1)).unwrap(),
        );
        let valid_api = UnitLedgerState {
            schema: LEDGER_STATE_SCHEMA.to_string(),
            unit: "api".to_string(),
            last_released: None,
            last_attempt: None,
        };
        files.insert(
            "state/api.json".to_string(),
            serde_json::to_vec(&valid_api).unwrap(),
        );
        assert!(LedgerState::from_tree(&files).is_ok());

        // Shadowing attempt: state/zzz.json declaring unit "api" must fail closed.
        let mut shadowed = files.clone();
        shadowed.insert(
            "state/zzz.json".to_string(),
            serde_json::to_vec(&valid_api).unwrap(),
        );
        let err = LedgerState::from_tree(&shadowed).unwrap_err();
        assert!(err.contains("expected 'zzz'"), "{err}");

        // Wrong schema version in state/<unit>.json must fail closed.
        let mut bad_schema = files;
        let wrong_schema = UnitLedgerState {
            schema: "fleet-ledger-state/v99".to_string(),
            unit: "api".to_string(),
            last_released: None,
            last_attempt: None,
        };
        bad_schema.insert(
            "state/api.json".to_string(),
            serde_json::to_vec(&wrong_schema).unwrap(),
        );
        let err = LedgerState::from_tree(&bad_schema).unwrap_err();
        assert!(err.contains("unexpected state schema"), "{err}");
    }

    #[test]
    fn apply_delta_and_render_reject_immutable_evidence_conflict_and_unit_mismatch() {
        let mut base = LedgerState::empty();
        base.evidence.insert(
            "evidence/api/abcdef123456-d1.json".to_string(),
            r#"{"ok":true}"#.to_string(),
        );

        // Idempotent identical evidence write is allowed.
        let mut idempotent = LedgerDelta::default();
        idempotent.evidence_files.insert(
            "evidence/api/abcdef123456-d1.json".to_string(),
            r#"{"ok":true}"#.to_string(),
        );
        assert!(base.apply_delta(&idempotent).is_ok());
        assert!(base.render_delta_files(&idempotent).is_ok());

        // Conflicting write to an existing immutable evidence path must fail closed in both paths.
        let mut conflict = LedgerDelta::default();
        conflict.evidence_files.insert(
            "evidence/api/abcdef123456-d1.json".to_string(),
            r#"{"ok":false}"#.to_string(),
        );
        let err_apply = base.apply_delta(&conflict).unwrap_err();
        assert!(err_apply.contains("immutable evidence blob"), "{err_apply}");
        let err_render = base.render_delta_files(&conflict).unwrap_err();
        assert!(
            err_render.contains("immutable evidence blob"),
            "{err_render}"
        );

        // Mismatched unit key vs state.unit must fail closed in both paths.
        let mut mismatch = LedgerDelta::default();
        mismatch.unit_states.insert(
            "worker".to_string(),
            UnitLedgerState {
                schema: LEDGER_STATE_SCHEMA.to_string(),
                unit: "api".to_string(),
                last_released: None,
                last_attempt: None,
            },
        );
        assert!(base.apply_delta(&mismatch).is_err());
        assert!(base.render_delta_files(&mismatch).is_err());
    }
}
