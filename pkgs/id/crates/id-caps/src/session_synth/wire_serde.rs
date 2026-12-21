//! Strict `#[serde(deny_unknown_fields)]` TOML/JSON wire adapters and
//! canonical CBOR codecs (`id_core::canonical_cbor`) for Pass 1–2 `id-caps`
//! types.

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value as CborValue;
use serde::{Deserialize, Serialize};

use crate::cap_agreement::{
    AgreementDiff, ApprovalDecision, CapGrantDiff, ConsentTrigger, DocStructureChange,
    OptionalClauseDiff,
};
use crate::cap_diff::CapDiff;
use crate::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    MAX_EXPR_DEPTH, MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES, OptionalClause, ParamVal,
    validate_requirements_doc,
};
use crate::declaration::{ContractVersion, ProviderIdentity};
use crate::platform_declaration::PlatformDeclaration;
use crate::specialization::{
    DivergenceSeverity, EquivalenceMode, SpecializationEntry, SpecializationKind,
    SpecializationManifest,
};

use super::{PreflightManifestError, hex_decode_32, hex_encode};

/// Strict TOML/JSON wire mirror of [`CapExpr`] using Track D §3.2
/// `cap`/`params` vs `op`/`items` syntax.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapExprToml {
    /// Capability name for a leaf atom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<String>,
    /// Scoped parameters for a leaf atom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<BTreeMap<String, ParamVal>>,
    /// Combinator operator (`"all_of"`, `"any_of"`, or `"prefer"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// Child expression items for a combinator node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Self>>,
}

impl CapExprToml {
    /// Convert this wire node into a validated [`CapExpr`].
    pub fn to_cap_expr(&self) -> Result<CapExpr, CapExprParseError> {
        self.to_cap_expr_inner(1)
    }

    fn to_cap_expr_inner(&self, depth: usize) -> Result<CapExpr, CapExprParseError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(CapExprParseError::DepthLimitExceeded {
                depth,
                max: MAX_EXPR_DEPTH,
            });
        }
        match (&self.cap, &self.op) {
            (Some(_), Some(_)) => Err(CapExprParseError::MalformedNode(
                "expression node cannot specify both `cap` and `op`".to_owned(),
            )),
            (None, None) => Err(CapExprParseError::MalformedNode(
                "expression node must specify either `cap` or `op`".to_owned(),
            )),
            (Some(cap), None) => {
                if self.items.is_some() {
                    return Err(CapExprParseError::MalformedNode(
                        "`items` is not allowed on a capability atom (`cap`)".to_owned(),
                    ));
                }
                Ok(CapExpr::Atom {
                    cap: cap.clone(),
                    params: self.params.clone().unwrap_or_default(),
                })
            }
            (None, Some(op)) => {
                if self.params.is_some() {
                    return Err(CapExprParseError::MalformedNode(
                        "`params` is not allowed on a combinator (`op`)".to_owned(),
                    ));
                }
                let Some(raw_items) = &self.items else {
                    return Err(CapExprParseError::MalformedNode(format!(
                        "combinator `{op}` requires an `items` array"
                    )));
                };
                let mut items = Vec::with_capacity(raw_items.len());
                for item in raw_items {
                    items.push(item.to_cap_expr_inner(depth + 1)?);
                }
                match op.as_str() {
                    "all_of" => Ok(CapExpr::AllOf(items)),
                    "any_of" => Ok(CapExpr::AnyOf(items)),
                    "prefer" => Ok(CapExpr::Prefer(items)),
                    other => Err(CapExprParseError::UnknownOperator(other.to_owned())),
                }
            }
        }
    }

    /// Convert a [`CapExpr`] into its deterministic wire representation.
    #[must_use]
    pub fn from_cap_expr(expr: &CapExpr) -> Self {
        match expr {
            CapExpr::Atom { cap, params } => Self {
                cap: Some(cap.clone()),
                params: (!params.is_empty()).then(|| params.clone()),
                op: None,
                items: None,
            },
            CapExpr::AllOf(items) => Self {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(items.iter().map(Self::from_cap_expr).collect()),
            },
            CapExpr::AnyOf(items) => Self {
                cap: None,
                params: None,
                op: Some("any_of".to_owned()),
                items: Some(items.iter().map(Self::from_cap_expr).collect()),
            },
            CapExpr::Prefer(items) => Self {
                cap: None,
                params: None,
                op: Some("prefer".to_owned()),
                items: Some(items.iter().map(Self::from_cap_expr).collect()),
            },
        }
    }
}

/// Strict TOML/JSON wire mirror of [`OptionalClause`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionalClauseToml {
    /// Unique identifier for this optional clause.
    pub id: String,
    /// Expression evaluated when attempting to grant this clause.
    pub expr: CapExprToml,
    /// Optional human-readable degradation note shown when ungranted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degrade_note: Option<String>,
}

/// Strict TOML/JSON wire mirror of [`CapRequirementsDoc`] suitable for
/// embedding in `app.toml` (`[capabilities.expr]`) and [`super::WorldPreflightManifest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapRequirementsToml {
    /// Schema version (must equal [`CAP_EXPR_SCHEMA_VERSION`] = `1`).
    pub schema_version: u32,
    /// Required capability expression.
    pub required: CapExprToml,
    /// Optional capability clauses that degrade gracefully when unavailable.
    #[serde(default)]
    pub optional: Vec<OptionalClauseToml>,
}

impl CapRequirementsToml {
    /// Empty trivially-satisfied v1 capability requirements (`AllOf([])`).
    #[must_use]
    pub fn empty_v1() -> Self {
        Self {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExprToml {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(Vec::new()),
            },
            optional: Vec::new(),
        }
    }

    /// Convert and validate into a [`CapRequirementsDoc`].
    pub fn to_requirements_doc(&self) -> Result<CapRequirementsDoc, CapExprParseError> {
        if self.optional.len() > MAX_OPTIONAL_CLAUSES {
            return Err(CapExprParseError::TooManyOptionalClauses {
                count: self.optional.len(),
                max: MAX_OPTIONAL_CLAUSES,
            });
        }
        let required = self.required.to_cap_expr()?;
        let mut optional = Vec::with_capacity(self.optional.len());
        for raw in &self.optional {
            optional.push(OptionalClause {
                id: raw.id.clone(),
                expr: raw.expr.to_cap_expr()?,
                degrade_note: raw.degrade_note.clone(),
            });
        }
        let doc = CapRequirementsDoc {
            schema_version: self.schema_version,
            required,
            optional,
        };
        validate_requirements_doc(&doc)?;
        Ok(doc)
    }

    /// Build a wire representation from a [`CapRequirementsDoc`].
    #[must_use]
    pub fn from_requirements_doc(doc: &CapRequirementsDoc) -> Self {
        Self {
            schema_version: doc.schema_version,
            required: CapExprToml::from_cap_expr(&doc.required),
            optional: doc
                .optional
                .iter()
                .map(|clause| OptionalClauseToml {
                    id: clause.id.clone(),
                    expr: CapExprToml::from_cap_expr(&clause.expr),
                    degrade_note: clause.degrade_note.clone(),
                })
                .collect(),
        }
    }
}

/// Strict JSON/TOML wire mirror of [`CapOfferSet`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapOfferSetWire {
    /// Map from capability name to parameter ceilings for that capability.
    #[serde(default)]
    pub caps: BTreeMap<String, BTreeMap<String, ParamVal>>,
}

impl CapOfferSetWire {
    /// Convert into [`CapOfferSet`].
    #[must_use]
    pub fn to_offer_set(&self) -> CapOfferSet {
        CapOfferSet {
            caps: self.caps.clone(),
        }
    }

    /// Build from [`CapOfferSet`].
    #[must_use]
    pub fn from_offer_set(set: &CapOfferSet) -> Self {
        Self {
            caps: set.caps.clone(),
        }
    }
}

/// Strict wire mirror of [`ContractVersion`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractVersionWire {
    /// Major contract version.
    pub major: u32,
    /// Minor contract version.
    pub minor: u32,
}

impl From<ContractVersion> for ContractVersionWire {
    fn from(v: ContractVersion) -> Self {
        Self {
            major: v.major,
            minor: v.minor,
        }
    }
}

impl From<ContractVersionWire> for ContractVersion {
    fn from(v: ContractVersionWire) -> Self {
        Self {
            major: v.major,
            minor: v.minor,
        }
    }
}

/// Strict JSON/TOML wire mirror of [`PlatformDeclaration`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformDeclarationWire {
    /// Declaration format version (`1`).
    pub format_version: u32,
    /// Platform name.
    pub platform: String,
    /// 64-character lowercase hex Ed25519 verifying key bytes.
    pub identity_hex: String,
    /// Forward-only declaration epoch.
    pub epoch: u64,
    /// Platform contract version.
    pub version: ContractVersionWire,
    /// Unix timestamp (seconds) when the declaration was issued.
    pub issued_at: u64,
    /// Optional absolute expiry timestamp (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Components provided by the platform.
    pub components: Vec<String>,
    /// Capability names offered by the platform (must belong to `CATALOG`).
    pub offered_capabilities: Vec<String>,
    /// Reserved extension families (`RESERVED_EXTENSIONS`).
    pub reserved_extensions: Vec<String>,
}

impl PlatformDeclarationWire {
    /// Build a wire DTO from a [`PlatformDeclaration`].
    #[must_use]
    pub fn from_declaration(decl: &PlatformDeclaration) -> Self {
        Self {
            format_version: decl.format_version,
            platform: decl.platform.clone(),
            identity_hex: hex_encode(&decl.identity.0),
            epoch: decl.epoch,
            version: ContractVersionWire::from(decl.version),
            issued_at: decl.issued_at,
            expires_at: decl.expires_at,
            components: decl.components.clone(),
            offered_capabilities: decl.offered_capabilities.clone(),
            reserved_extensions: decl.reserved_extensions.clone(),
        }
    }

    /// Convert back into a [`PlatformDeclaration`], rejecting malformed hex keys.
    pub fn to_declaration(&self) -> Result<PlatformDeclaration, PreflightManifestError> {
        let key_bytes = hex_decode_32(&self.identity_hex, "platform_declaration.identity_hex")?;
        Ok(PlatformDeclaration {
            format_version: self.format_version,
            platform: self.platform.clone(),
            identity: ProviderIdentity(key_bytes),
            epoch: self.epoch,
            version: ContractVersion::from(self.version),
            issued_at: self.issued_at,
            expires_at: self.expires_at,
            components: self.components.clone(),
            offered_capabilities: self.offered_capabilities.clone(),
            reserved_extensions: self.reserved_extensions.clone(),
        })
    }
}

/// Serializable wire mirror of [`CapDiff`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapDiffWire {
    /// Newly disclosed capability classes not covered by the baseline.
    pub new_classes: Vec<String>,
}

impl From<&CapDiff> for CapDiffWire {
    fn from(diff: &CapDiff) -> Self {
        Self {
            new_classes: diff.new_classes.clone(),
        }
    }
}

/// Serializable wire mirror of [`AgreementDiff`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgreementDiffWire {
    /// Lowercase hex BLAKE3 digest of the baseline agreement.
    pub baseline_hash: String,
    /// Lowercase hex BLAKE3 digest of the candidate agreement.
    pub candidate_hash: String,
    /// Per-capability structural diffs.
    pub cap_diffs: Vec<CapGrantDiff>,
    /// Per-optional-clause structural diffs.
    pub optional_diffs: Vec<OptionalClauseDiff>,
    /// Structural document-level changes.
    pub doc_changes: Vec<DocStructureChange>,
    /// `#12921` disclosure class diff when computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disclosure_diff: Option<CapDiffWire>,
    /// Compound risk combinations newly introduced in candidate.
    pub compound_escalation_added: Vec<String>,
    /// True iff agreements are structurally equivalent.
    pub is_equivalent: bool,
    /// True iff any widening, sideways change, or escalation occurred.
    pub has_widening: bool,
    /// True iff any narrowing or degradation occurred.
    pub has_narrowing: bool,
}

impl From<&AgreementDiff> for AgreementDiffWire {
    fn from(diff: &AgreementDiff) -> Self {
        Self {
            baseline_hash: hex_encode(&diff.baseline_hash),
            candidate_hash: hex_encode(&diff.candidate_hash),
            cap_diffs: diff.cap_diffs.clone(),
            optional_diffs: diff.optional_diffs.clone(),
            doc_changes: diff.doc_changes.clone(),
            disclosure_diff: diff.disclosure_diff.as_ref().map(CapDiffWire::from),
            compound_escalation_added: diff.compound_escalation_added.clone(),
            is_equivalent: diff.is_equivalent(),
            has_widening: diff.has_widening(),
            has_narrowing: diff.has_narrowing(),
        }
    }
}

/// Serializable wire mirror of [`ConsentTrigger`] using owned strings so
/// deserialization does not require `'de: 'static`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "trigger", rename_all = "snake_case")]
pub enum ConsentTriggerWire {
    /// Baseline or candidate agreement failed cryptographic integrity checks.
    IntegrityInvalid {
        /// Which side failed integrity verification (`"baseline"` or `"candidate"`).
        side: String,
    },
    /// A new capability was added.
    CapabilityAdded {
        /// Added capability name.
        cap: String,
    },
    /// A capability parameter strictly widened.
    ParameterWidened {
        /// Capability name.
        cap: String,
        /// Parameter key.
        key: String,
    },
    /// A capability parameter changed sideways or was unrecognized.
    ParameterSideways {
        /// Capability name.
        cap: String,
        /// Parameter key.
        key: String,
    },
    /// An optional clause became granted or was newly added as granted.
    OptionalNewlyGranted {
        /// Optional clause identifier.
        id: String,
    },
    /// A new required capability appeared in the requirements document.
    NewRequiredClause {
        /// Newly required capability name.
        cap: String,
    },
    /// Previously optional capability was promoted to required.
    OptionalPromotedToRequired {
        /// Optional clause identifier.
        optional_id: String,
    },
    /// A `Prefer` combinator inverted branch priorities.
    PreferPriorityInversion,
    /// `#12921` disclosure classes expanded beyond the baseline.
    NewDisclosureClass {
        /// Newly disclosed class names.
        classes: Vec<String>,
    },
    /// Candidate newly combined high-risk capabilities.
    CompoundEscalationAdded {
        /// Compound risk identifier.
        risk: String,
    },
    /// Policy disabled silent auto-approval for equivalent agreements.
    EquivalentPolicyDisabled,
    /// Policy disabled silent auto-approval for strict narrowing.
    NarrowingPolicyDisabled,
    /// Policy disabled silent auto-approval for optional clause degradation.
    OptionalDegradationPolicyDisabled,
}

impl From<&ConsentTrigger> for ConsentTriggerWire {
    fn from(trigger: &ConsentTrigger) -> Self {
        match trigger {
            ConsentTrigger::IntegrityInvalid { side } => Self::IntegrityInvalid {
                side: (*side).to_owned(),
            },
            ConsentTrigger::CapabilityAdded { cap } => Self::CapabilityAdded { cap: cap.clone() },
            ConsentTrigger::ParameterWidened { cap, key } => Self::ParameterWidened {
                cap: cap.clone(),
                key: key.clone(),
            },
            ConsentTrigger::ParameterSideways { cap, key } => Self::ParameterSideways {
                cap: cap.clone(),
                key: key.clone(),
            },
            ConsentTrigger::OptionalNewlyGranted { id } => {
                Self::OptionalNewlyGranted { id: id.clone() }
            }
            ConsentTrigger::NewRequiredClause { cap } => {
                Self::NewRequiredClause { cap: cap.clone() }
            }
            ConsentTrigger::OptionalPromotedToRequired { optional_id } => {
                Self::OptionalPromotedToRequired {
                    optional_id: optional_id.clone(),
                }
            }
            ConsentTrigger::PreferPriorityInversion => Self::PreferPriorityInversion,
            ConsentTrigger::NewDisclosureClass { classes } => Self::NewDisclosureClass {
                classes: classes.clone(),
            },
            ConsentTrigger::CompoundEscalationAdded { risk } => {
                Self::CompoundEscalationAdded { risk: risk.clone() }
            }
            ConsentTrigger::EquivalentPolicyDisabled => Self::EquivalentPolicyDisabled,
            ConsentTrigger::NarrowingPolicyDisabled => Self::NarrowingPolicyDisabled,
            ConsentTrigger::OptionalDegradationPolicyDisabled => {
                Self::OptionalDegradationPolicyDisabled
            }
        }
    }
}

/// Serializable wire mirror of [`ApprovalDecision`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ApprovalDecisionWire {
    /// Candidate is structurally equivalent to baseline; auto-approved silently.
    AutoApproveEquivalent {
        /// Computed diff.
        diff: AgreementDiffWire,
    },
    /// Candidate is strictly narrower than baseline; auto-approved with re-baseline.
    AutoApproveSilentNarrowing {
        /// Computed diff.
        diff: AgreementDiffWire,
        /// Always `true` so callers narrow the persisted baseline.
        must_rebaseline: bool,
    },
    /// Explicit user consent is mandatory before connecting.
    RequireExplicitConsent {
        /// Deterministic list of consent triggers.
        triggers: Vec<ConsentTriggerWire>,
        /// Full structural diff.
        diff: AgreementDiffWire,
    },
}

impl ApprovalDecisionWire {
    /// True iff the decision allows proceeding without explicit re-consent.
    #[must_use]
    pub const fn is_auto_approved(&self) -> bool {
        matches!(
            self,
            Self::AutoApproveEquivalent { .. } | Self::AutoApproveSilentNarrowing { .. }
        )
    }
}

impl From<&ApprovalDecision> for ApprovalDecisionWire {
    fn from(decision: &ApprovalDecision) -> Self {
        match decision {
            ApprovalDecision::AutoApproveEquivalent { diff } => Self::AutoApproveEquivalent {
                diff: AgreementDiffWire::from(diff),
            },
            ApprovalDecision::AutoApproveSilentNarrowing {
                diff,
                must_rebaseline,
            } => Self::AutoApproveSilentNarrowing {
                diff: AgreementDiffWire::from(diff),
                must_rebaseline: *must_rebaseline,
            },
            ApprovalDecision::RequireExplicitConsent { triggers, diff } => {
                Self::RequireExplicitConsent {
                    triggers: triggers.iter().map(ConsentTriggerWire::from).collect(),
                    diff: AgreementDiffWire::from(diff),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Canonical CBOR helpers (id_core::canonical_cbor::Value)
// ---------------------------------------------------------------------------

pub(crate) const fn cbor_i64(val: i64) -> CborValue {
    if val >= 0 {
        CborValue::UInt(val.cast_unsigned())
    } else {
        CborValue::Int(val)
    }
}

pub(crate) fn cbor_to_i64(
    val: &CborValue,
    field: &'static str,
) -> Result<i64, PreflightManifestError> {
    match val {
        CborValue::UInt(n) => {
            i64::try_from(*n).map_err(|err| PreflightManifestError::InvalidField {
                field,
                detail: format!("integer out of i64 range: {err}"),
            })
        }
        CborValue::Int(n) => Ok(*n),
        _ => Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected integer".to_owned(),
        }),
    }
}

pub(crate) fn cbor_to_u64(
    val: &CborValue,
    field: &'static str,
) -> Result<u64, PreflightManifestError> {
    match val {
        CborValue::UInt(n) => Ok(*n),
        _ => Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected unsigned integer".to_owned(),
        }),
    }
}

pub(crate) fn cbor_to_u32(
    val: &CborValue,
    field: &'static str,
) -> Result<u32, PreflightManifestError> {
    let n = cbor_to_u64(val, field)?;
    u32::try_from(n).map_err(|err| PreflightManifestError::InvalidField {
        field,
        detail: format!("integer out of u32 range: {err}"),
    })
}

pub(crate) fn cbor_to_bool(
    val: &CborValue,
    field: &'static str,
) -> Result<bool, PreflightManifestError> {
    match val {
        CborValue::Bool(b) => Ok(*b),
        _ => Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected boolean".to_owned(),
        }),
    }
}

pub(crate) fn cbor_to_text<'a>(
    val: &'a CborValue,
    field: &'static str,
) -> Result<&'a str, PreflightManifestError> {
    match val {
        CborValue::Text(s) => Ok(s.as_str()),
        _ => Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected UTF-8 text string".to_owned(),
        }),
    }
}

pub(crate) fn cbor_to_map<'a>(
    val: &'a CborValue,
    field: &'static str,
) -> Result<BTreeMap<&'a str, &'a CborValue>, PreflightManifestError> {
    let CborValue::Map(entries) = val else {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected CBOR map".to_owned(),
        });
    };
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        let key = cbor_to_text(k, field)?;
        if map.insert(key, v).is_some() {
            return Err(PreflightManifestError::InvalidField {
                field,
                detail: format!("duplicate key `{key}`"),
            });
        }
    }
    Ok(map)
}

pub(crate) fn ensure_allowed_keys(
    map: &BTreeMap<&str, &CborValue>,
    allowed: &[&str],
    field: &'static str,
) -> Result<(), PreflightManifestError> {
    for key in map.keys() {
        if !allowed.contains(key) {
            return Err(PreflightManifestError::InvalidField {
                field,
                detail: format!("unknown field `{key}`"),
            });
        }
    }
    Ok(())
}

pub(crate) fn req_key<'a>(
    map: &BTreeMap<&str, &'a CborValue>,
    key: &'static str,
) -> Result<&'a CborValue, PreflightManifestError> {
    map.get(key)
        .copied()
        .ok_or_else(|| PreflightManifestError::InvalidField {
            field: key,
            detail: "missing required field".to_owned(),
        })
}

pub(crate) fn param_val_to_cbor(val: &ParamVal) -> CborValue {
    match val {
        ParamVal::Str(s) => CborValue::Text(s.clone()),
        ParamVal::Int(n) => cbor_i64(*n),
        ParamVal::Bool(b) => CborValue::Bool(*b),
        ParamVal::StrList(list) => {
            CborValue::Array(list.iter().map(|s| CborValue::Text(s.clone())).collect())
        }
    }
}

pub(crate) fn param_val_from_cbor(val: &CborValue) -> Result<ParamVal, PreflightManifestError> {
    match val {
        CborValue::Text(s) => Ok(ParamVal::Str(s.clone())),
        CborValue::UInt(_) | CborValue::Int(_) => Ok(ParamVal::Int(cbor_to_i64(val, "param")?)),
        CborValue::Bool(b) => Ok(ParamVal::Bool(*b)),
        CborValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(cbor_to_text(item, "param.str_list")?.to_owned());
            }
            Ok(ParamVal::StrList(out))
        }
        _ => Err(PreflightManifestError::InvalidField {
            field: "param",
            detail: "expected string, integer, bool, or string list".to_owned(),
        }),
    }
}

pub(crate) fn params_map_to_cbor(params: &BTreeMap<String, ParamVal>) -> CborValue {
    CborValue::Map(
        params
            .iter()
            .map(|(k, v)| (CborValue::Text(k.clone()), param_val_to_cbor(v)))
            .collect(),
    )
}

pub(crate) fn params_map_from_cbor(
    val: &CborValue,
    field: &'static str,
) -> Result<BTreeMap<String, ParamVal>, PreflightManifestError> {
    let map = cbor_to_map(val, field)?;
    let mut out = BTreeMap::new();
    for (k, v) in map {
        out.insert(k.to_owned(), param_val_from_cbor(v)?);
    }
    Ok(out)
}

pub(crate) fn cap_expr_to_cbor(expr: &CapExpr) -> CborValue {
    match expr {
        CapExpr::Atom { cap, params } => CborValue::Map(vec![
            (
                CborValue::Text("kind".to_owned()),
                CborValue::Text("atom".to_owned()),
            ),
            (
                CborValue::Text("cap".to_owned()),
                CborValue::Text(cap.clone()),
            ),
            (
                CborValue::Text("params".to_owned()),
                params_map_to_cbor(params),
            ),
        ]),
        CapExpr::AllOf(items) => CborValue::Map(vec![
            (
                CborValue::Text("kind".to_owned()),
                CborValue::Text("all_of".to_owned()),
            ),
            (
                CborValue::Text("items".to_owned()),
                CborValue::Array(items.iter().map(cap_expr_to_cbor).collect()),
            ),
        ]),
        CapExpr::AnyOf(items) => CborValue::Map(vec![
            (
                CborValue::Text("kind".to_owned()),
                CborValue::Text("any_of".to_owned()),
            ),
            (
                CborValue::Text("items".to_owned()),
                CborValue::Array(items.iter().map(cap_expr_to_cbor).collect()),
            ),
        ]),
        CapExpr::Prefer(items) => CborValue::Map(vec![
            (
                CborValue::Text("kind".to_owned()),
                CborValue::Text("prefer".to_owned()),
            ),
            (
                CborValue::Text("items".to_owned()),
                CborValue::Array(items.iter().map(cap_expr_to_cbor).collect()),
            ),
        ]),
    }
}

pub(crate) fn cap_expr_from_cbor(
    val: &CborValue,
    depth: usize,
    total_nodes: &mut usize,
) -> Result<CapExpr, PreflightManifestError> {
    if depth > MAX_EXPR_DEPTH {
        return Err(PreflightManifestError::InvalidRequirements(format!(
            "expression depth {depth} exceeds {MAX_EXPR_DEPTH}"
        )));
    }
    *total_nodes = total_nodes.saturating_add(1);
    if *total_nodes > MAX_EXPR_NODES {
        return Err(PreflightManifestError::InvalidRequirements(format!(
            "expression node count {} exceeds {MAX_EXPR_NODES}",
            *total_nodes
        )));
    }
    let map = cbor_to_map(val, "cap_expr")?;
    let kind = cbor_to_text(req_key(&map, "kind")?, "cap_expr.kind")?;
    match kind {
        "atom" => {
            ensure_allowed_keys(&map, &["kind", "cap", "params"], "cap_expr")?;
            let cap = cbor_to_text(req_key(&map, "cap")?, "cap_expr.cap")?.to_owned();
            let params = params_map_from_cbor(req_key(&map, "params")?, "cap_expr.params")?;
            Ok(CapExpr::Atom { cap, params })
        }
        "all_of" | "any_of" | "prefer" => {
            ensure_allowed_keys(&map, &["kind", "items"], "cap_expr")?;
            let CborValue::Array(raw_items) = req_key(&map, "items")? else {
                return Err(PreflightManifestError::InvalidField {
                    field: "cap_expr.items",
                    detail: "expected CBOR array".to_owned(),
                });
            };
            let mut items = Vec::with_capacity(raw_items.len());
            for item in raw_items {
                items.push(cap_expr_from_cbor(item, depth + 1, total_nodes)?);
            }
            match kind {
                "all_of" => Ok(CapExpr::AllOf(items)),
                "any_of" => Ok(CapExpr::AnyOf(items)),
                _ => Ok(CapExpr::Prefer(items)),
            }
        }
        other => Err(PreflightManifestError::InvalidRequirements(format!(
            "unknown cap_expr kind `{other}`"
        ))),
    }
}

pub(crate) fn requirements_to_cbor(doc: &CapRequirementsDoc) -> CborValue {
    let optional = doc
        .optional
        .iter()
        .map(|clause| {
            let mut entries = vec![
                (
                    CborValue::Text("id".to_owned()),
                    CborValue::Text(clause.id.clone()),
                ),
                (
                    CborValue::Text("expr".to_owned()),
                    cap_expr_to_cbor(&clause.expr),
                ),
            ];
            entries.push((
                CborValue::Text("degrade_note".to_owned()),
                match &clause.degrade_note {
                    Some(note) => CborValue::Text(note.clone()),
                    None => CborValue::Null,
                },
            ));
            CborValue::Map(entries)
        })
        .collect();
    CborValue::Map(vec![
        (
            CborValue::Text("schema_version".to_owned()),
            CborValue::UInt(u64::from(doc.schema_version)),
        ),
        (
            CborValue::Text("required".to_owned()),
            cap_expr_to_cbor(&doc.required),
        ),
        (
            CborValue::Text("optional".to_owned()),
            CborValue::Array(optional),
        ),
    ])
}

pub(crate) fn requirements_from_cbor(
    val: &CborValue,
) -> Result<CapRequirementsDoc, PreflightManifestError> {
    let map = cbor_to_map(val, "requirements")?;
    ensure_allowed_keys(
        &map,
        &["schema_version", "required", "optional"],
        "requirements",
    )?;
    let schema_version = cbor_to_u32(
        req_key(&map, "schema_version")?,
        "requirements.schema_version",
    )?;
    let mut total_nodes = 0usize;
    let required = cap_expr_from_cbor(req_key(&map, "required")?, 1, &mut total_nodes)?;
    let CborValue::Array(raw_opt) = req_key(&map, "optional")? else {
        return Err(PreflightManifestError::InvalidField {
            field: "requirements.optional",
            detail: "expected CBOR array".to_owned(),
        });
    };
    if raw_opt.len() > MAX_OPTIONAL_CLAUSES {
        return Err(PreflightManifestError::InvalidRequirements(format!(
            "optional clause count {} exceeds {MAX_OPTIONAL_CLAUSES}",
            raw_opt.len()
        )));
    }
    let mut optional = Vec::with_capacity(raw_opt.len());
    for entry in raw_opt {
        let emap = cbor_to_map(entry, "requirements.optional[]")?;
        ensure_allowed_keys(
            &emap,
            &["id", "expr", "degrade_note"],
            "requirements.optional[]",
        )?;
        let id = cbor_to_text(req_key(&emap, "id")?, "requirements.optional[].id")?.to_owned();
        let expr = cap_expr_from_cbor(req_key(&emap, "expr")?, 1, &mut total_nodes)?;
        let degrade_note = match req_key(&emap, "degrade_note")? {
            CborValue::Null => None,
            other => Some(cbor_to_text(other, "requirements.optional[].degrade_note")?.to_owned()),
        };
        optional.push(OptionalClause {
            id,
            expr,
            degrade_note,
        });
    }
    let doc = CapRequirementsDoc {
        schema_version,
        required,
        optional,
    };
    validate_requirements_doc(&doc)
        .map_err(|err| PreflightManifestError::InvalidRequirements(err.to_string()))?;
    Ok(doc)
}

pub(crate) fn offer_set_to_cbor(set: &CapOfferSetWire) -> CborValue {
    CborValue::Map(
        set.caps
            .iter()
            .map(|(cap, params)| (CborValue::Text(cap.clone()), params_map_to_cbor(params)))
            .collect(),
    )
}

pub(crate) fn offer_set_from_cbor(
    val: &CborValue,
    field: &'static str,
) -> Result<CapOfferSetWire, PreflightManifestError> {
    let map = cbor_to_map(val, field)?;
    let mut caps = BTreeMap::new();
    for (cap, params_val) in map {
        caps.insert(cap.to_owned(), params_map_from_cbor(params_val, field)?);
    }
    Ok(CapOfferSetWire { caps })
}

pub(crate) fn strings_to_cbor(items: &[String]) -> CborValue {
    CborValue::Array(items.iter().map(|s| CborValue::Text(s.clone())).collect())
}

pub(crate) fn strings_from_cbor(
    val: &CborValue,
    field: &'static str,
) -> Result<Vec<String>, PreflightManifestError> {
    let CborValue::Array(items) = val else {
        return Err(PreflightManifestError::InvalidField {
            field,
            detail: "expected CBOR array of strings".to_owned(),
        });
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(cbor_to_text(item, field)?.to_owned());
    }
    Ok(out)
}

pub(crate) fn platform_decl_to_cbor(decl: &PlatformDeclarationWire) -> CborValue {
    CborValue::Map(vec![
        (
            CborValue::Text("format_version".to_owned()),
            CborValue::UInt(u64::from(decl.format_version)),
        ),
        (
            CborValue::Text("platform".to_owned()),
            CborValue::Text(decl.platform.clone()),
        ),
        (
            CborValue::Text("identity_hex".to_owned()),
            CborValue::Text(decl.identity_hex.clone()),
        ),
        (
            CborValue::Text("epoch".to_owned()),
            CborValue::UInt(decl.epoch),
        ),
        (
            CborValue::Text("version_major".to_owned()),
            CborValue::UInt(u64::from(decl.version.major)),
        ),
        (
            CborValue::Text("version_minor".to_owned()),
            CborValue::UInt(u64::from(decl.version.minor)),
        ),
        (
            CborValue::Text("issued_at".to_owned()),
            CborValue::UInt(decl.issued_at),
        ),
        (
            CborValue::Text("expires_at".to_owned()),
            match decl.expires_at {
                Some(ts) => CborValue::UInt(ts),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("components".to_owned()),
            strings_to_cbor(&decl.components),
        ),
        (
            CborValue::Text("offered_capabilities".to_owned()),
            strings_to_cbor(&decl.offered_capabilities),
        ),
        (
            CborValue::Text("reserved_extensions".to_owned()),
            strings_to_cbor(&decl.reserved_extensions),
        ),
    ])
}

pub(crate) fn platform_decl_from_cbor(
    val: &CborValue,
) -> Result<PlatformDeclarationWire, PreflightManifestError> {
    let map = cbor_to_map(val, "platform_declaration")?;
    ensure_allowed_keys(
        &map,
        &[
            "format_version",
            "platform",
            "identity_hex",
            "epoch",
            "version_major",
            "version_minor",
            "issued_at",
            "expires_at",
            "components",
            "offered_capabilities",
            "reserved_extensions",
        ],
        "platform_declaration",
    )?;
    let expires_at = match req_key(&map, "expires_at")? {
        CborValue::Null => None,
        other => Some(cbor_to_u64(other, "platform_declaration.expires_at")?),
    };
    Ok(PlatformDeclarationWire {
        format_version: cbor_to_u32(
            req_key(&map, "format_version")?,
            "platform_declaration.format_version",
        )?,
        platform: cbor_to_text(req_key(&map, "platform")?, "platform_declaration.platform")?
            .to_owned(),
        identity_hex: cbor_to_text(
            req_key(&map, "identity_hex")?,
            "platform_declaration.identity_hex",
        )?
        .to_owned(),
        epoch: cbor_to_u64(req_key(&map, "epoch")?, "platform_declaration.epoch")?,
        version: ContractVersionWire {
            major: cbor_to_u32(
                req_key(&map, "version_major")?,
                "platform_declaration.version_major",
            )?,
            minor: cbor_to_u32(
                req_key(&map, "version_minor")?,
                "platform_declaration.version_minor",
            )?,
        },
        issued_at: cbor_to_u64(
            req_key(&map, "issued_at")?,
            "platform_declaration.issued_at",
        )?,
        expires_at,
        components: strings_from_cbor(
            req_key(&map, "components")?,
            "platform_declaration.components",
        )?,
        offered_capabilities: strings_from_cbor(
            req_key(&map, "offered_capabilities")?,
            "platform_declaration.offered_capabilities",
        )?,
        reserved_extensions: strings_from_cbor(
            req_key(&map, "reserved_extensions")?,
            "platform_declaration.reserved_extensions",
        )?,
    })
}

pub(crate) fn parse_equivalence_mode(raw: &str) -> Result<EquivalenceMode, PreflightManifestError> {
    match raw {
        "identical-rules" => Ok(EquivalenceMode::IdenticalRules),
        "platform-divergent" => Ok(EquivalenceMode::PlatformDivergent),
        other => Err(PreflightManifestError::InvalidSpecializations(format!(
            "unknown equivalence mode `{other}`"
        ))),
    }
}

pub(crate) fn parse_specialization_kind(
    raw: &str,
) -> Result<SpecializationKind, PreflightManifestError> {
    match raw {
        "raw-html" => Ok(SpecializationKind::RawHtml),
        "raw-css" => Ok(SpecializationKind::RawCss),
        "raw-http-headers" => Ok(SpecializationKind::RawHttpHeaders),
        "http-cookies" => Ok(SpecializationKind::HttpCookies),
        "http-sse-stream" => Ok(SpecializationKind::HttpSseStream),
        "kitty-graphics" => Ok(SpecializationKind::KittyGraphics),
        "kitty-keyboard" => Ok(SpecializationKind::KittyKeyboard),
        "terminal-keybindings" => Ok(SpecializationKind::TerminalKeybindings),
        "gemini-client-cert" => Ok(SpecializationKind::GeminiClientCert),
        "local-fs-access" => Ok(SpecializationKind::LocalFsAccess),
        "native-engine-hook" => Ok(SpecializationKind::NativeEngineHook),
        other => Err(PreflightManifestError::InvalidSpecializations(format!(
            "unknown specialization kind `{other}`"
        ))),
    }
}

pub(crate) fn parse_divergence_severity(
    raw: &str,
) -> Result<DivergenceSeverity, PreflightManifestError> {
    match raw {
        "cosmetic-only" => Ok(DivergenceSeverity::CosmeticOnly),
        "ergonomic-enhanced" => Ok(DivergenceSeverity::ErgonomicEnhanced),
        "feature-extended" => Ok(DivergenceSeverity::FeatureExtended),
        "rules-divergent" => Ok(DivergenceSeverity::RulesDivergent),
        other => Err(PreflightManifestError::InvalidSpecializations(format!(
            "unknown divergence severity `{other}`"
        ))),
    }
}

pub(crate) fn specializations_to_cbor(spec: &SpecializationManifest) -> CborValue {
    let mut sorted_entries: Vec<&SpecializationEntry> = spec.entries.iter().collect();
    sorted_entries.sort_by(|a, b| (&a.id, &a.platform).cmp(&(&b.id, &b.platform)));
    let entries = sorted_entries
        .into_iter()
        .map(|e| {
            let mut caps = e.requires_capabilities.clone();
            caps.sort();
            CborValue::Map(vec![
                (
                    CborValue::Text("id".to_owned()),
                    CborValue::Text(e.id.clone()),
                ),
                (
                    CborValue::Text("platform".to_owned()),
                    CborValue::Text(e.platform.clone()),
                ),
                (
                    CborValue::Text("kind".to_owned()),
                    CborValue::Text(e.kind.wire_name().to_owned()),
                ),
                (
                    CborValue::Text("divergence".to_owned()),
                    CborValue::Text(e.divergence.wire_name().to_owned()),
                ),
                (
                    CborValue::Text("summary".to_owned()),
                    CborValue::Text(e.summary.clone()),
                ),
                (
                    CborValue::Text("affects_other_platforms".to_owned()),
                    CborValue::Bool(e.affects_other_platforms),
                ),
                (
                    CborValue::Text("other_platform_behavior".to_owned()),
                    CborValue::Text(e.other_platform_behavior.clone()),
                ),
                (
                    CborValue::Text("requires_capabilities".to_owned()),
                    strings_to_cbor(&caps),
                ),
                (
                    CborValue::Text("params".to_owned()),
                    params_map_to_cbor(&e.params),
                ),
            ])
        })
        .collect();
    CborValue::Map(vec![
        (
            CborValue::Text("schema_version".to_owned()),
            CborValue::UInt(u64::from(spec.schema_version)),
        ),
        (
            CborValue::Text("portable_core".to_owned()),
            CborValue::Text(spec.portable_core.clone()),
        ),
        (
            CborValue::Text("default_equivalence".to_owned()),
            CborValue::Text(spec.default_equivalence.wire_name().to_owned()),
        ),
        (
            CborValue::Text("entries".to_owned()),
            CborValue::Array(entries),
        ),
    ])
}

pub(crate) fn specializations_from_cbor(
    val: &CborValue,
) -> Result<SpecializationManifest, PreflightManifestError> {
    let map = cbor_to_map(val, "specializations")?;
    ensure_allowed_keys(
        &map,
        &[
            "schema_version",
            "portable_core",
            "default_equivalence",
            "entries",
        ],
        "specializations",
    )?;
    let schema_version = cbor_to_u32(
        req_key(&map, "schema_version")?,
        "specializations.schema_version",
    )?;
    let portable_core = cbor_to_text(
        req_key(&map, "portable_core")?,
        "specializations.portable_core",
    )?
    .to_owned();
    let default_equivalence = parse_equivalence_mode(cbor_to_text(
        req_key(&map, "default_equivalence")?,
        "specializations.default_equivalence",
    )?)?;
    let CborValue::Array(raw_entries) = req_key(&map, "entries")? else {
        return Err(PreflightManifestError::InvalidField {
            field: "specializations.entries",
            detail: "expected CBOR array".to_owned(),
        });
    };
    let mut entries = Vec::with_capacity(raw_entries.len());
    for raw in raw_entries {
        let emap = cbor_to_map(raw, "specializations.entries[]")?;
        ensure_allowed_keys(
            &emap,
            &[
                "id",
                "platform",
                "kind",
                "divergence",
                "summary",
                "affects_other_platforms",
                "other_platform_behavior",
                "requires_capabilities",
                "params",
            ],
            "specializations.entries[]",
        )?;
        entries.push(SpecializationEntry {
            id: cbor_to_text(req_key(&emap, "id")?, "specializations.entries[].id")?.to_owned(),
            platform: cbor_to_text(
                req_key(&emap, "platform")?,
                "specializations.entries[].platform",
            )?
            .to_owned(),
            kind: parse_specialization_kind(cbor_to_text(
                req_key(&emap, "kind")?,
                "specializations.entries[].kind",
            )?)?,
            divergence: parse_divergence_severity(cbor_to_text(
                req_key(&emap, "divergence")?,
                "specializations.entries[].divergence",
            )?)?,
            summary: cbor_to_text(
                req_key(&emap, "summary")?,
                "specializations.entries[].summary",
            )?
            .to_owned(),
            affects_other_platforms: cbor_to_bool(
                req_key(&emap, "affects_other_platforms")?,
                "specializations.entries[].affects_other_platforms",
            )?,
            other_platform_behavior: cbor_to_text(
                req_key(&emap, "other_platform_behavior")?,
                "specializations.entries[].other_platform_behavior",
            )?
            .to_owned(),
            requires_capabilities: strings_from_cbor(
                req_key(&emap, "requires_capabilities")?,
                "specializations.entries[].requires_capabilities",
            )?,
            params: params_map_from_cbor(
                req_key(&emap, "params")?,
                "specializations.entries[].params",
            )?,
        });
    }
    Ok(SpecializationManifest {
        schema_version,
        portable_core,
        default_equivalence,
        entries,
    })
}
