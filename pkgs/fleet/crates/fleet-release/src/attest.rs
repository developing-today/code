//! Release attestation blocks (`release-attestation:v1`, R-ATT-1), evidence
//! envelopes (`fleet-release-evidence/v1`), canonical JSON serialization, and
//! a zero-dependency pure FIPS 180-4 SHA-256 implementation.
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bump::{ChangeClass, DeployKind};
use crate::grammar::{
    Digest, Sha, Slug, TagParseError, UnitName, UtcStamp, format_version, parse_version,
};
use crate::plan::Refusal;
use crate::prerelease::is_dirty_version_string;
use crate::version::{Tag, Version};

/// Header line of every v1 attestation block (shared with `pkgs/deploy/deploy.py`).
pub const ATTESTATION_HEADER: &str = "release-attestation:v1";

/// Default gate identity for per-unit evidence attestation (supersedes `main-gate`).
pub const DEFAULT_GATE_ID: &str = "unit-evidence/v1";

/// Release stage recorded in an attestation block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AttestStage {
    PreRelease,
    Release,
}

impl AttestStage {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pre-release" => Some(Self::PreRelease),
            "release" => Some(Self::Release),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PreRelease => "pre-release",
            Self::Release => "release",
        }
    }
}

impl fmt::Display for AttestStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One judged workflow/check run inside an attestation block (`run:` line).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GateRun {
    pub name: String,
    pub run_id: u64,
    pub conclusion: String,
    pub head_sha: Sha,
}

impl GateRun {
    pub fn format_line(&self) -> String {
        format!(
            "run: {} {} {} {}",
            self.name, self.run_id, self.conclusion, self.head_sha
        )
    }

    /// Parse `<name> <run_id> <conclusion> <head_sha>`.
    /// Check names may contain spaces, so split from the right (`rsplitn(4, ' ')`)
    /// matching `pkgs/deploy/deploy.py` L2548.
    pub fn parse_value(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let mut iter = trimmed.rsplitn(4, ' ');
        let sha_str = iter.next()?;
        let conclusion = iter.next()?;
        let run_id_str = iter.next()?;
        let name = iter.next()?.trim();
        if name.is_empty() || name.contains('\n') || name.contains('\r') {
            return None;
        }
        let run_id: u64 = run_id_str.parse().ok()?;
        let head_sha = Sha::full(sha_str).ok()?;
        if conclusion != "success" {
            return None;
        }
        Some(Self {
            name: name.to_string(),
            run_id,
            conclusion: conclusion.to_string(),
            head_sha,
        })
    }
}

/// Parsed or to-be-composed `release-attestation:v1` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attestation {
    pub unit: UnitName,
    pub version: Version,
    pub commit: Sha,
    pub gate: String,
    pub runs: Vec<GateRun>,
    pub actor: String,
    pub tool: String,
    pub at: UtcStamp,
    // Additive v1 keys (tolerated by legacy readers):
    pub kind: Option<DeployKind>,
    pub stage: Option<AttestStage>,
    pub seq: Option<u64>,
    pub deploy_id: Option<String>,
    pub artifact: Option<Digest>,
    pub input_hash: Option<Digest>,
    pub class: Option<ChangeClass>,
    pub evidence_digest: Option<Digest>,
    /// Repo tag only: unit tags minted in the same atomic transaction (R-BUMP-6).
    pub unit_tags: Vec<String>,
}

impl Attestation {
    /// Compose the canonical `release-attestation:v1` message.
    /// Always emits `unit:` (never legacy `app:`).
    pub fn compose(&self) -> String {
        let mut lines = Vec::new();
        lines.push(ATTESTATION_HEADER.to_string());
        lines.push(format!("unit: {}", self.unit.as_str()));
        lines.push(format!("version: {}", format_version(&self.version)));
        lines.push(format!("commit: {}", self.commit.as_str()));
        lines.push(format!("gate: {}", self.gate));
        for run in &self.runs {
            lines.push(run.format_line());
        }
        lines.push(format!("actor: {}", self.actor));
        lines.push(format!("tool: {}", self.tool));
        lines.push(format!("at: {}", self.at.to_rfc3339()));
        if let Some(kind) = self.kind {
            lines.push(format!("kind: {}", kind.as_str()));
        }
        if let Some(stage) = self.stage {
            lines.push(format!("stage: {}", stage.as_str()));
        }
        if let Some(seq) = self.seq {
            lines.push(format!("seq: {seq}"));
        }
        if let Some(deploy_id) = &self.deploy_id {
            lines.push(format!("deploy: {deploy_id}"));
        }
        if let Some(artifact) = &self.artifact {
            lines.push(format!("artifact: {}", artifact.as_str()));
        }
        if let Some(input_hash) = &self.input_hash {
            lines.push(format!("input-hash: {}", input_hash.as_str()));
        }
        if let Some(class) = self.class {
            lines.push(format!("class: {}", class.as_str()));
        }
        if let Some(ev) = &self.evidence_digest {
            lines.push(format!("evidence: {}", ev.as_str()));
        }
        for tag in &self.unit_tags {
            lines.push(format!("tag: {tag}"));
        }
        lines.join("\n")
    }

    /// Fail-closed parser for `release-attestation:v1`.
    ///
    /// Accepts `unit:` and legacy `app:` (rejects if both are present).
    /// Returns `None` on any malformed header, duplicate known key, bad
    /// version/sha/digest, zero `run:` lines, non-`success` run, or
    /// `run.head_sha != commit`. Unknown additive keys are ignored for
    /// forward compatibility.
    pub fn parse(message: &str) -> Option<Self> {
        let mut lines = message.lines();
        let header = lines.next()?.trim();
        if header != ATTESTATION_HEADER {
            return None;
        }
        let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
        let mut runs: Vec<GateRun> = Vec::new();
        let mut unit_tags: Vec<String> = Vec::new();
        let mut saw_unit_key = false;
        let mut saw_app_key = false;

        for raw_line in lines {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, val) = line.split_once(':')?;
            let key = key.trim();
            let val = val.trim();
            match key {
                "run" => {
                    runs.push(GateRun::parse_value(val)?);
                }
                "tag" => {
                    if val.is_empty()
                        || val
                            .bytes()
                            .any(|b| b <= 0x20 || b == 0x7f)
                        || unit_tags.iter().any(|existing| existing == val)
                    {
                        return None;
                    }
                    unit_tags.push(val.to_string());
                }
                "unit" => {
                    if saw_unit_key || saw_app_key {
                        return None;
                    }
                    saw_unit_key = true;
                    fields.insert("unit", val);
                }
                "app" => {
                    if saw_unit_key || saw_app_key {
                        return None;
                    }
                    saw_app_key = true;
                    fields.insert("unit", val);
                }
                "version" | "commit" | "gate" | "actor" | "tool" | "at" | "kind" | "stage"
                | "seq" | "deploy" | "artifact" | "input-hash" | "class" | "evidence" => {
                    if fields.insert(key, val).is_some() {
                        return None;
                    }
                }
                _ => {
                    // Tolerate unknown future additive keys.
                }
            }
        }

        let unit = UnitName::new(fields.get("unit")?).ok()?;
        let version = parse_version(fields.get("version")?).ok()?;
        let commit = Sha::full(fields.get("commit")?).ok()?;
        let gate = fields.get("gate")?.to_string();
        if gate.is_empty() {
            return None;
        }
        if runs.is_empty() {
            return None;
        }
        for run in &runs {
            if run.conclusion != "success" || run.head_sha != commit {
                return None;
            }
        }
        let actor = fields.get("actor")?.to_string();
        if actor.is_empty() {
            return None;
        }
        let tool = fields.get("tool")?.to_string();
        if tool.is_empty() {
            return None;
        }
        let at = UtcStamp::from_rfc3339(fields.get("at")?)
            .or_else(|_| UtcStamp::parse_compact(fields.get("at").copied().unwrap_or("")))
            .ok()?;

        let kind = match fields.get("kind") {
            Some(v) => Some(DeployKind::parse(v)?),
            None => None,
        };
        let stage = match fields.get("stage") {
            Some(v) => Some(AttestStage::parse(v)?),
            None => None,
        };
        let seq = match fields.get("seq") {
            Some(v) => {
                if v.is_empty()
                    || !v.bytes().all(|b| b.is_ascii_digit())
                    || (v.len() > 1 && v.starts_with('0'))
                {
                    return None;
                }
                Some(v.parse::<u64>().ok()?)
            }
            None => None,
        };
        let deploy_id = match fields.get("deploy") {
            Some(v) => {
                if v.len() != 16
                    || !v
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                {
                    return None;
                }
                Some((*v).to_string())
            }
            None => None,
        };
        let artifact = match fields.get("artifact") {
            Some(v) => Some(Digest::parse(v).ok()?),
            None => None,
        };
        let input_hash = match fields.get("input-hash") {
            Some(v) => Some(Digest::parse(v).ok()?),
            None => None,
        };
        let class = match fields.get("class") {
            Some(v) => Some(ChangeClass::parse(v)?),
            None => None,
        };
        let evidence_digest = match fields.get("evidence") {
            Some(v) => Some(Digest::parse(v).ok()?),
            None => None,
        };

        Some(Self {
            unit,
            version,
            commit,
            gate,
            runs,
            actor,
            tool,
            at,
            kind,
            stage,
            seq,
            deploy_id,
            artifact,
            input_hash,
            class,
            evidence_digest,
            unit_tags,
        })
    }

    /// Verify that this attestation names the exact `(tag.unit, tag.version, commit)`.
    pub fn verify_tag(&self, tag: &Tag, commit: &Sha) -> bool {
        &self.unit == &tag.unit && &self.version == &tag.version && &self.commit == commit
    }

    /// Convenience check for required fields (R-ATT-1).
    pub fn is_complete(&self) -> bool {
        !self.gate.is_empty()
            && !self.runs.is_empty()
            && !self.actor.is_empty()
            && !self.tool.is_empty()
            && self
                .runs
                .iter()
                .all(|r| r.conclusion == "success" && r.head_sha == self.commit)
    }
}

/// Schema identifier for per-unit release evidence envelopes.
pub const EVIDENCE_SCHEMA: &str = "fleet-release-evidence/v1";

/// Schema identifier for multi-unit evidence bundles passed to `fleet release`.
pub const EVIDENCE_SET_SCHEMA: &str = "fleet-release-evidence-set/v1";

/// One check entry in `fleet-release-evidence/v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceCheck {
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub run_id: Option<u64>,
    #[serde(default)]
    pub run_url: Option<String>,
    pub conclusion: String,
    pub head_sha: String,
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}

/// Destination metadata in `fleet-release-evidence/v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceDestination {
    pub class: String,
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
}

/// Live verification record in `fleet-release-evidence/v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveVerify {
    pub kind: String,
    pub url: String,
    pub expect: String,
    pub observed: String,
    pub ok: bool,
    pub at: String,
}

/// Timing breakdown (seconds) separated per ORIGINAL_REQUEST §1.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReleaseTimings {
    #[serde(default)]
    pub queue_s: f64,
    #[serde(default)]
    pub build_s: f64,
    #[serde(default)]
    pub test_s: f64,
    #[serde(default)]
    pub deploy_s: f64,
}

/// Workflow run metadata in `fleet-release-evidence/v1`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMetadata {
    pub id: u64,
    #[serde(default = "default_attempt")]
    pub attempt: u32,
    #[serde(default)]
    pub url: Option<String>,
}

fn default_attempt() -> u32 {
    1
}

/// Per-unit release evidence envelope (`fleet-release-evidence/v1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub schema: String,
    pub unit: String,
    pub sha: String,
    #[serde(default)]
    pub batch: Option<String>,
    #[serde(default)]
    pub input_hash: Option<String>,
    pub artifact_digest: String,
    #[serde(default = "default_artifact_kind")]
    pub artifact_kind: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub reported_version: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    pub checks: Vec<EvidenceCheck>,
    pub outcome: String,
    pub destination: EvidenceDestination,
    #[serde(default)]
    pub live_verify: Option<LiveVerify>,
    #[serde(default)]
    pub timings: ReleaseTimings,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub run: Option<RunMetadata>,
}

fn default_artifact_kind() -> String {
    "binary".to_string()
}

/// Multi-unit evidence bundle (`fleet-release-evidence-set/v1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceSet {
    pub schema: String,
    pub units: Vec<Evidence>,
}

impl Evidence {
    /// Validate evidence strictly against the requested `(unit, sha, artifact)`.
    /// Fail closed: returns all refusals discovered.
    pub fn validate(
        &self,
        unit: &UnitName,
        sha: &Sha,
        artifact: &Digest,
    ) -> Result<Vec<GateRun>, Vec<Refusal>> {
        let mut refusals = Vec::new();
        if self.schema != EVIDENCE_SCHEMA {
            refusals.push(Refusal::EvidenceMismatch {
                unit: unit.to_string(),
                field: "schema".to_string(),
            });
        }
        if self.unit != unit.as_str() {
            refusals.push(Refusal::EvidenceMismatch {
                unit: unit.to_string(),
                field: "unit".to_string(),
            });
        }
        if self.sha != sha.as_str() {
            match Sha::full(&self.sha) {
                Ok(found) => refusals.push(Refusal::EvidenceStale {
                    unit: unit.to_string(),
                    expected: sha.clone(),
                    found,
                }),
                Err(_) => refusals.push(Refusal::EvidenceMismatch {
                    unit: unit.to_string(),
                    field: "sha".to_string(),
                }),
            }
        }
        if self.artifact_digest != artifact.as_str() {
            refusals.push(Refusal::EvidenceMismatch {
                unit: unit.to_string(),
                field: "artifact_digest".to_string(),
            });
        }
        if self.outcome != "success" {
            refusals.push(Refusal::OutcomeNotSuccess {
                unit: unit.to_string(),
                outcome: self.outcome.clone(),
            });
        }
        // Check reported_version for dirty marker (R-PRE-5).
        if let Some(rep) = &self.reported_version {
            if is_dirty_version_string(rep) {
                refusals.push(Refusal::DirtyArtifact {
                    unit: unit.to_string(),
                });
            }
        }
        if let Some(ver) = &self.version {
            if is_dirty_version_string(ver) {
                refusals.push(Refusal::DirtyArtifact {
                    unit: unit.to_string(),
                });
            }
        }
        // Validate timings are finite and non-negative.
        for (label, val) in [
            ("timings.queue_s", self.timings.queue_s),
            ("timings.build_s", self.timings.build_s),
            ("timings.test_s", self.timings.test_s),
            ("timings.deploy_s", self.timings.deploy_s),
        ] {
            if !val.is_finite() || val < 0.0 {
                refusals.push(Refusal::EvidenceMismatch {
                    unit: unit.to_string(),
                    field: label.to_string(),
                });
            }
        }
        // Destination class must be explicitly populated.
        if self.destination.class.trim().is_empty() {
            refusals.push(Refusal::EvidenceMismatch {
                unit: unit.to_string(),
                field: "destination.class".to_string(),
            });
        }
        // Destination live verification requirement:
        // required unless class is `release-asset` or `none`.
        let live_verify_valid = |lv: &LiveVerify| {
            let at_valid = UtcStamp::from_rfc3339(lv.at.trim())
                .or_else(|_| UtcStamp::parse_compact(lv.at.trim()))
                .is_ok();
            lv.ok
                && !lv.kind.trim().is_empty()
                && !lv.url.trim().is_empty()
                && !lv.expect.trim().is_empty()
                && !lv.observed.trim().is_empty()
                && lv.observed == lv.expect
                && at_valid
        };
        let needs_live_verify =
            self.destination.class != "release-asset" && self.destination.class != "none";
        if needs_live_verify {
            match &self.live_verify {
                Some(lv) if live_verify_valid(lv) => {}
                _ => refusals.push(Refusal::LiveVerifyFailed {
                    unit: unit.to_string(),
                }),
            }
        } else if let Some(lv) = &self.live_verify {
            if !live_verify_valid(lv) {
                refusals.push(Refusal::LiveVerifyFailed {
                    unit: unit.to_string(),
                });
            }
        }

        // Validate required checks.
        let required_checks: Vec<&EvidenceCheck> =
            self.checks.iter().filter(|c| c.required).collect();
        if required_checks.is_empty() {
            refusals.push(Refusal::GateNotGreen {
                unit: unit.to_string(),
                detail: "at least one required check is needed".to_string(),
            });
        }
        let mut gate_runs = Vec::new();
        let mut seen_names: BTreeSet<String> = BTreeSet::new();
        for check in required_checks {
            let head = match Sha::full(&check.head_sha) {
                Ok(h) => h,
                Err(_) => {
                    refusals.push(Refusal::EvidenceMismatch {
                        unit: unit.to_string(),
                        field: format!("checks[{}].head_sha", check.name),
                    });
                    continue;
                }
            };
            if head != *sha {
                refusals.push(Refusal::EvidenceStale {
                    unit: unit.to_string(),
                    expected: sha.clone(),
                    found: head,
                });
                continue;
            }
            if check.conclusion != "success" {
                refusals.push(Refusal::GateNotGreen {
                    unit: unit.to_string(),
                    detail: format!("check '{}' concluded '{}'", check.name, check.conclusion),
                });
                continue;
            }
            let name = check
                .name
                .replace('\n', " ")
                .replace('\r', " ")
                .trim()
                .to_string();
            if name.is_empty() {
                refusals.push(Refusal::EvidenceMismatch {
                    unit: unit.to_string(),
                    field: "checks[].name".to_string(),
                });
                continue;
            }
            if seen_names.insert(name.clone()) {
                gate_runs.push(GateRun {
                    name,
                    run_id: check.run_id.unwrap_or(0),
                    conclusion: "success".to_string(),
                    head_sha: head,
                });
            }
        }

        if let Some(ih) = &self.input_hash {
            if Digest::parse(ih).is_err() {
                refusals.push(Refusal::EvidenceMismatch {
                    unit: unit.to_string(),
                    field: "input_hash".to_string(),
                });
            }
        }

        if refusals.is_empty() {
            Ok(gate_runs)
        } else {
            Err(refusals)
        }
    }

    /// Return the canonical JSON bytes (sorted object keys, compact UTF-8).
    pub fn canonical_json(&self) -> Result<String, TagParseError> {
        let val = serde_json::to_value(self)
            .map_err(|e| TagParseError::InvalidBuildMeta(e.to_string()))?;
        Ok(canonical_json_value(&val))
    }

    /// SHA-256 digest (`sha256:<64hex>`) of canonical JSON.
    pub fn digest(&self) -> Result<Digest, TagParseError> {
        let json = self.canonical_json()?;
        let hex = sha256_hex(json.as_bytes());
        Digest::from_hex(&hex)
    }

    /// Parse either a single `fleet-release-evidence/v1` or a
    /// `fleet-release-evidence-set/v1` JSON string.
    pub fn parse_single_or_set(raw: &str) -> Result<Vec<Self>, String> {
        let val: Value =
            serde_json::from_str(raw).map_err(|e| format!("invalid evidence JSON: {e}"))?;
        let schema = val
            .get("schema")
            .and_then(Value::as_str)
            .ok_or_else(|| "evidence JSON missing 'schema' field".to_string())?;
        match schema {
            EVIDENCE_SCHEMA => {
                let ev: Evidence = serde_json::from_value(val)
                    .map_err(|e| format!("invalid {EVIDENCE_SCHEMA}: {e}"))?;
                Ok(vec![ev])
            }
            EVIDENCE_SET_SCHEMA => {
                let set: EvidenceSet = serde_json::from_value(val)
                    .map_err(|e| format!("invalid {EVIDENCE_SET_SCHEMA}: {e}"))?;
                if set.units.is_empty() {
                    return Err(format!(
                        "{EVIDENCE_SET_SCHEMA} must contain at least one unit"
                    ));
                }
                let mut seen_units = BTreeSet::new();
                for ev in &set.units {
                    if ev.schema != EVIDENCE_SCHEMA {
                        return Err(format!(
                            "unsupported child evidence schema '{}' for unit '{}' in {EVIDENCE_SET_SCHEMA}",
                            ev.schema, ev.unit
                        ));
                    }
                    if !seen_units.insert(ev.unit.as_str()) {
                        return Err(format!(
                            "duplicate unit '{}' in {EVIDENCE_SET_SCHEMA}",
                            ev.unit
                        ));
                    }
                }
                Ok(set.units)
            }
            other => Err(format!("unsupported evidence schema '{other}'")),
        }
    }

    /// Helper to parse a `Slug` for actor if non-empty.
    pub fn actor_slug(&self) -> Option<Slug> {
        Slug::from_raw(&self.actor).ok()
    }
}

/// Deterministic deploy id: first 16 lowercase hex chars of
/// `sha256(kind | sha | sorted(unit=artifact))`.
pub fn compute_deploy_id(
    kind: DeployKind,
    sha: &Sha,
    unit_artifacts: &BTreeMap<UnitName, Digest>,
) -> String {
    let mut parts = Vec::with_capacity(2 + unit_artifacts.len());
    parts.push(kind.as_str().to_string());
    parts.push(sha.as_str().to_string());
    for (u, d) in unit_artifacts {
        parts.push(format!("{}={}", u.as_str(), d.as_str()));
    }
    let joined = parts.join("|");
    sha256_hex(joined.as_bytes())[..16].to_string()
}

/// Canonical JSON serialization with sorted object keys and no extra whitespace.
pub fn canonical_json_value(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json_value).collect();
            format!("[{}]", inner.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    let key_json = serde_json::to_string(k).unwrap_or_else(|_| "\"\"".to_string());
                    let val_json = canonical_json_value(&map[k]);
                    format!("{key_json}:{val_json}")
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
    }
}

// ---------------------------------------------------------------------------
// Pure FIPS 180-4 SHA-256 (zero external crate dependencies)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Compute SHA-256 of `data` as 32 raw bytes.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            let j = i * 4;
            w[i] = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Compute lowercase hex SHA-256 digest of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let bytes = sha256_bytes(data);
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_sha() -> Sha {
        Sha::full("0123456789abcdef0123456789abcdef01234567").unwrap()
    }

    fn sample_digest() -> Digest {
        Digest::parse("sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
            .unwrap()
    }

    fn sample_evidence(sha: &Sha, digest: &Digest) -> Evidence {
        Evidence {
            schema: EVIDENCE_SCHEMA.to_string(),
            unit: "fleet".to_string(),
            sha: sha.as_str().to_string(),
            batch: None,
            input_hash: None,
            artifact_digest: digest.as_str().to_string(),
            artifact_kind: "binary".to_string(),
            version: Some("0.1.0".to_string()),
            reported_version: Some("0.1.0".to_string()),
            tag: None,
            checks: vec![EvidenceCheck {
                name: "cargo test".to_string(),
                kind: None,
                run_id: Some(7),
                run_url: None,
                conclusion: "success".to_string(),
                head_sha: sha.as_str().to_string(),
                required: true,
            }],
            outcome: "success".to_string(),
            destination: EvidenceDestination {
                class: "worker".to_string(),
                env: None,
                channel: None,
            },
            live_verify: Some(LiveVerify {
                kind: "http".to_string(),
                url: "https://example.invalid/health".to_string(),
                expect: "0.1.0".to_string(),
                observed: "0.1.0".to_string(),
                ok: true,
                at: "2026-12-23T04:00:00Z".to_string(),
            }),
            timings: ReleaseTimings::default(),
            actor: "bot".to_string(),
            tool: "fleet-release".to_string(),
            at: "2026-12-23T04:00:00Z".to_string(),
            run: None,
        }
    }

    #[test]
    fn live_verify_ok_with_mismatched_observed_fails_closed() {
        let sha = sample_sha();
        let digest = sample_digest();
        let unit = UnitName::new("fleet").unwrap();
        let mut ev = sample_evidence(&sha, &digest);
        ev.live_verify.as_mut().unwrap().observed = "0.0.9".to_string();

        let refusals = ev
            .validate(&unit, &sha, &digest)
            .expect_err("ok: true with observed != expect must fail closed");
        assert!(
            refusals
                .iter()
                .any(|r| matches!(r, Refusal::LiveVerifyFailed { .. }))
        );
    }

    #[test]
    fn blank_destination_class_is_rejected() {
        let sha = sample_sha();
        let digest = sample_digest();
        let unit = UnitName::new("fleet").unwrap();
        let mut ev = sample_evidence(&sha, &digest);
        ev.destination.class = "   ".to_string();

        let refusals = ev
            .validate(&unit, &sha, &digest)
            .expect_err("blank destination.class must fail closed");
        assert!(refusals.iter().any(|r| matches!(
            r,
            Refusal::EvidenceMismatch { field, .. } if field == "destination.class"
        )));
    }

    #[test]
    fn parse_single_or_set_rejects_empty_and_duplicate_unit_sets() {
        let empty = format!(r#"{{"schema":"{EVIDENCE_SET_SCHEMA}","units":[]}}"#);
        let err = Evidence::parse_single_or_set(&empty).expect_err("empty set must fail");
        assert!(err.contains("at least one unit"), "err: {err}");

        let sha = sample_sha();
        let digest = sample_digest();
        let ev = sample_evidence(&sha, &digest);
        let dup_set = EvidenceSet {
            schema: EVIDENCE_SET_SCHEMA.to_string(),
            units: vec![ev.clone(), ev],
        };
        let raw = serde_json::to_string(&dup_set).unwrap();
        let err = Evidence::parse_single_or_set(&raw).expect_err("duplicate unit must fail");
        assert!(err.contains("duplicate unit"), "err: {err}");
    }

    #[test]
    fn attestation_parse_rejects_duplicate_tags_and_noncanonical_seq() {
        let sha = sample_sha();
        let dup_tags = format!(
            "{ATTESTATION_HEADER}\nunit: repo\nversion: 0.1.0\ncommit: {sha}\ngate: unit-evidence/v1\nrun: cargo 7 success {sha}\nactor: bot\ntool: fleet-release\nat: 2026-12-23T04:00:00Z\ntag: api/v0.1.0\ntag: api/v0.1.0\n"
        );
        assert!(Attestation::parse(&dup_tags).is_none());

        let leading_zero_seq = format!(
            "{ATTESTATION_HEADER}\nunit: fleet\nversion: 0.1.0\ncommit: {sha}\ngate: unit-evidence/v1\nrun: cargo 7 success {sha}\nactor: bot\ntool: fleet-release\nat: 2026-12-23T04:00:00Z\nseq: 007\n"
        );
        assert!(Attestation::parse(&leading_zero_seq).is_none());
    }

    #[test]
    fn live_verify_rejects_blank_url_or_invalid_timestamp_and_set_rejects_bad_child_schema() {
        let sha = sample_sha();
        let digest = sample_digest();
        let unit = UnitName::new("fleet").unwrap();

        let mut bad_url = sample_evidence(&sha, &digest);
        bad_url.live_verify.as_mut().unwrap().url = "   ".to_string();
        assert!(bad_url.validate(&unit, &sha, &digest).is_err());

        let mut bad_at = sample_evidence(&sha, &digest);
        bad_at.live_verify.as_mut().unwrap().at = "not-a-timestamp".to_string();
        assert!(bad_at.validate(&unit, &sha, &digest).is_err());

        let mut bad_child = sample_evidence(&sha, &digest);
        bad_child.schema = "fleet-release-evidence/v99".to_string();
        let set = EvidenceSet {
            schema: EVIDENCE_SET_SCHEMA.to_string(),
            units: vec![bad_child],
        };
        let raw = serde_json::to_string(&set).unwrap();
        let err = Evidence::parse_single_or_set(&raw).expect_err("bad child schema must fail");
        assert!(err.contains("unsupported child evidence schema"), "{err}");
    }
}
