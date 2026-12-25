//! Data model for `deploy-units/v1` registries and `deploy-records/v1` release
//! record inputs.
//!
//! Registry structs use `deny_unknown_fields` so typos in `deploy/units.json`
//! fail strictly at parse time. Record structs validate `schema` and reject
//! duplicate unit keys while ignoring unknown fields for forward compatibility
//! with future M2 provenance fields.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const REGISTRY_SCHEMA: &str = "deploy-units/v1";
pub const RECORDS_SCHEMA: &str = "deploy-records/v1";
pub const PLAN_SCHEMA: &str = "deploy-plan/v1";
pub const REGISTRY_CHECK_SCHEMA: &str = "deploy-registry-check/v1";
pub const HASH_ALGO: &str = "fu-hash/1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    InvalidJson(String),
    WrongSchema {
        expected: &'static str,
        found: String,
    },
    DuplicateUnitRecord(String),
    InvalidRecord {
        unit: String,
        detail: String,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::InvalidJson(e) => write!(f, "invalid JSON: {e}"),
            ParseError::WrongSchema { expected, found } => {
                write!(f, "unsupported schema {found:?}; expected {expected:?}")
            }
            ParseError::DuplicateUnitRecord(u) => {
                write!(f, "duplicate unit record key {u:?} in records file")
            }
            ParseError::InvalidRecord { unit, detail } => {
                write!(f, "invalid record for unit {unit:?}: {detail}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Top-level `deploy-units/v1` registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub schema: String,
    pub map_version: u64,
    pub defaults: Defaults,
    pub shared: BTreeMap<String, SharedSet>,
    pub units: Vec<Unit>,
    #[serde(default)]
    pub exclusions: Vec<Exclusion>,
    #[serde(default)]
    pub classified_paths: Vec<ClassifiedPath>,
}

impl Registry {
    pub fn from_json_str(raw: &str) -> Result<Self, ParseError> {
        let reg: Self =
            serde_json::from_str(raw).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
        if reg.schema != REGISTRY_SCHEMA {
            return Err(ParseError::WrongSchema {
                expected: REGISTRY_SCHEMA,
                found: reg.schema,
            });
        }
        Ok(reg)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnmappedPolicy {
    Conservative,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum UnmappedScope {
    #[default]
    All,
    NearestOrAll,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    pub unmapped_policy: UnmappedPolicy,
    #[serde(default)]
    pub unmapped_scope: UnmappedScope,
    #[serde(default)]
    pub ignored_globs: Vec<String>,
    #[serde(default)]
    pub bot_globs: Vec<String>,
    #[serde(default)]
    pub mirror_files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SharedAffects {
    All,
    Users,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedSet {
    pub globs: Vec<String>,
    pub explain: String,
    pub affects: SharedAffects,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnitKind {
    Binary,
    Worker,
    Container,
    Iac,
    LaptopService,
    SystemdSet,
    Pages,
    RecordOnly,
    Android,
    Pkg,
}

impl UnitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            UnitKind::Binary => "binary",
            UnitKind::Worker => "worker",
            UnitKind::Container => "container",
            UnitKind::Iac => "iac",
            UnitKind::LaptopService => "laptop-service",
            UnitKind::SystemdSet => "systemd-set",
            UnitKind::Pages => "pages",
            UnitKind::RecordOnly => "record-only",
            UnitKind::Android => "android",
            UnitKind::Pkg => "pkg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub id: String,
    pub kind: UnitKind,
    pub owner: String,
    pub paths: Vec<String>,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default)]
    pub keep_ignored: Vec<String>,
    #[serde(default)]
    pub mirror_files: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub uses_shared: Vec<String>,
    #[serde(default)]
    pub lockfiles: Vec<String>,
    #[serde(default)]
    pub tooling: Vec<String>,
    #[serde(default)]
    pub iac_inputs: Vec<String>,
    pub build: BuildSpec,
    pub test: TestSpec,
    pub artifact: ArtifactSpec,
    pub destination: DestinationSpec,
    pub verify: VerifySpec,
    pub tags: TagSpec,
    pub migration: MigrationSpec,
    #[serde(default)]
    pub workflows: Vec<String>,
    #[serde(default)]
    pub services_nix_target: Option<String>,
    #[serde(default)]
    pub live_resources: Vec<LiveResource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSpec {
    pub tool: String,
    pub target: Option<String>,
    pub remote_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSpec {
    pub suite: Option<String>,
    pub registry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactSpec {
    #[serde(rename = "type")]
    pub artifact_type: String,
    pub name: String,
    pub identity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestinationSpec {
    pub class: String,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    pub serialize_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifySpec {
    pub kind: String,
    pub url: Option<String>,
    pub expect: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagSpec {
    pub prefix: String,
    #[serde(default)]
    pub legacy_ignore: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationSpec {
    pub status: String,
    pub issue: Option<u64>,
    pub exclusion_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IacState {
    Unmanaged,
    Imported,
    Managed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveResource {
    #[serde(rename = "type")]
    pub resource_type: String,
    pub id: String,
    pub iac: IacState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub id: String,
    pub reason: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub review_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassifiedPath {
    pub globs: Vec<String>,
    pub class: String,
    pub reason: String,
}

/// Top-level `deploy-records/v1` input produced by M2 from tags/ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Records {
    pub schema: String,
    #[serde(default, deserialize_with = "deserialize_unique_unit_records")]
    pub units: BTreeMap<String, UnitRecord>,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            schema: RECORDS_SCHEMA.to_string(),
            units: BTreeMap::new(),
        }
    }
}

impl Records {
    pub fn from_json_str(raw: &str) -> Result<Self, ParseError> {
        let records: Self =
            serde_json::from_str(raw).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
        if records.schema != RECORDS_SCHEMA {
            return Err(ParseError::WrongSchema {
                expected: RECORDS_SCHEMA,
                found: records.schema,
            });
        }
        records.validate_formats()?;
        Ok(records)
    }

    pub fn validate_formats(&self) -> Result<(), ParseError> {
        for (unit, rec) in &self.units {
            if let Some(rel) = &rec.last_released {
                if !is_valid_oid(&rel.sha) {
                    return Err(ParseError::InvalidRecord {
                        unit: unit.clone(),
                        detail: format!(
                            "last_released.sha {:?} is not a 40/64-hex commit OID",
                            rel.sha
                        ),
                    });
                }
                if let Some(h) = &rel.input_hash
                    && !is_valid_hash_ref(h)
                {
                    return Err(ParseError::InvalidRecord {
                        unit: unit.clone(),
                        detail: format!(
                            "last_released.input_hash {h:?} is not valid hex or sha256:<hex>"
                        ),
                    });
                }
                if let Some(h) = &rel.own_hash
                    && !is_valid_hash_ref(h)
                {
                    return Err(ParseError::InvalidRecord {
                        unit: unit.clone(),
                        detail: format!(
                            "last_released.own_hash {h:?} is not valid hex or sha256:<hex>"
                        ),
                    });
                }
            }
            if let Some(att) = &rec.last_attempt {
                if !is_valid_oid(&att.sha) {
                    return Err(ParseError::InvalidRecord {
                        unit: unit.clone(),
                        detail: format!(
                            "last_attempt.sha {:?} is not a 40/64-hex commit OID",
                            att.sha
                        ),
                    });
                }
                if let Some(h) = &att.input_hash
                    && !is_valid_hash_ref(h)
                {
                    return Err(ParseError::InvalidRecord {
                        unit: unit.clone(),
                        detail: format!(
                            "last_attempt.input_hash {h:?} is not valid hex or sha256:<hex>"
                        ),
                    });
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UnitRecord {
    #[serde(default)]
    pub last_released: Option<ReleasedRecord>,
    #[serde(default)]
    pub last_attempt: Option<AttemptRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasedRecord {
    pub sha: String,
    #[serde(default)]
    pub input_hash: Option<String>,
    #[serde(default)]
    pub own_hash: Option<String>,
    #[serde(default)]
    pub hash_algo: Option<String>,
    #[serde(default)]
    pub map_version: Option<u64>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AttemptOutcome {
    Released,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub sha: String,
    #[serde(default)]
    pub input_hash: Option<String>,
    pub outcome: AttemptOutcome,
    #[serde(default)]
    pub batch: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
}

/// Normalize an optional `sha256:` prefix away for hash comparisons.
pub fn normalize_hash(h: &str) -> &str {
    h.strip_prefix("sha256:").unwrap_or(h)
}

pub fn is_valid_oid(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !s.bytes().all(|b| b == b'0')
}

pub fn is_valid_hash_ref(s: &str) -> bool {
    let bare = normalize_hash(s);
    bare.len() == 64
        && bare
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn deserialize_unique_unit_records<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, UnitRecord>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueMapVisitor;

    impl<'de> serde::de::Visitor<'de> for UniqueMapVisitor {
        type Value = BTreeMap<String, UnitRecord>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of unique unit id to unit record")
        }

        fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
        where
            M: serde::de::MapAccess<'de>,
        {
            let mut map = BTreeMap::new();
            while let Some((key, value)) = access.next_entry::<String, UnitRecord>()? {
                if map.contains_key(&key) {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate unit record key {key:?}"
                    )));
                }
                map.insert(key, value);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueMapVisitor)
}
