//! Bounded, monotonic capability-requirement expression language (`IDEA-0446` / `IDEA-0534`).
//!
//! Apps declare capability requirements as a bounded expression tree supporting
//! conjunction ([`CapExpr::AllOf`]), least-privilege disjunction
//! ([`CapExpr::AnyOf`]), strict fallback preference ([`CapExpr::Prefer`]), and
//! scoped capability atoms ([`CapExpr::Atom`]), alongside optional clauses that
//! degrade gracefully when unavailable.
//!
//! ## Monotonicity (No Negation)
//!
//! By design (Track D §3.1), [`CapExpr`] intentionally has **no `Not` operator**
//! and no arithmetic constraints. Omitting negation guarantees monotonicity:
//! widening a host ceiling or client offer set can never break an already
//! satisfied expression, and parameter narrowing against ceilings is sound and
//! decidable in linear time.
//!
//! ## Fail-Closed Guarantees
//!
//! - Unknown capability names, wildcards (`"*"`), dynamic markers (`"<unknown>"`),
//!   and the test-only [`crate::world_caps::TEST_PROVIDER_NAME`] always fail
//!   closed with [`ShortfallReason::UnknownCapability`].
//! - Unknown parameters or mismatched parameter types fail closed with
//!   [`ShortfallReason::UnknownParameter`] or
//!   [`ShortfallReason::InvalidParameterType`].
//! - Widening any scoped parameter beyond the host ceiling or client offer
//!   fails closed with [`ShortfallReason::ParamNarrowingViolation`].
//! - Empty choice combinators (`AnyOf([])`, `Prefer([])`) fail closed with
//!   [`ShortfallReason::EmptyChoice`], whereas `AllOf([])` is trivially
//!   satisfied (a pure app with no capability requirements).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

use crate::cap_diff;
use crate::http_fetch_url::validate_http_fetch_entry;
use crate::platform_declaration::PlatformDeclaration;
use crate::preflight::OfferedSide;
use crate::world_caps::{ProviderRegistry, UNKNOWN_CAP_USAGE_KEY};

/// Current schema version for [`CapRequirementsDoc`].
pub const CAP_EXPR_SCHEMA_VERSION: u32 = 1;

/// Maximum nesting depth of a [`CapExpr`] tree (denial-of-service bound).
pub const MAX_EXPR_DEPTH: usize = 16;

/// Maximum total AST nodes across a [`CapRequirementsDoc`] (denial-of-service bound).
pub const MAX_EXPR_NODES: usize = 256;

/// Maximum number of optional clauses in one [`CapRequirementsDoc`].
pub const MAX_OPTIONAL_CLAUSES: usize = 64;

/// Domain-separation prefix hashed into [`EvalOutcome::Satisfied::agreement_digest`].
const AGREEMENT_DIGEST_DOMAIN: &[u8] = b"id.cap-agreement.v1";

/// Name of the test-only registry probe provider that must always fail closed
/// regardless of compile-time feature flags.
const TEST_PROBE_NAME: &str = "RegistryProbe";

/// Typed parameter value used in capability atoms and specialization entries.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(untagged)]
pub enum ParamVal {
    /// UTF-8 string parameter.
    Str(String),
    /// Signed 64-bit integer parameter.
    Int(i64),
    /// Boolean parameter.
    Bool(bool),
    /// Ordered list of UTF-8 strings.
    StrList(Vec<String>),
}

impl ParamVal {
    /// Borrow the inner string if this is [`ParamVal::Str`].
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Return the inner integer if this is [`ParamVal::Int`].
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Return the inner boolean if this is [`ParamVal::Bool`].
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Borrow the inner string slice if this is [`ParamVal::StrList`].
    #[must_use]
    pub fn as_str_list(&self) -> Option<&[String]> {
        match self {
            Self::StrList(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Canonical lowercase type tag for diagnostics and schema errors.
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Str(_) => "string",
            Self::Int(_) => "integer",
            Self::Bool(_) => "boolean",
            Self::StrList(_) => "string_list",
        }
    }
}

impl<'de> Deserialize<'de> for ParamVal {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ParamValVisitor;

        impl<'de> Visitor<'de> for ParamValVisitor {
            type Value = ParamVal;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string, integer, boolean, or list of strings")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(ParamVal::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                Ok(ParamVal::Int(value))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                i64::try_from(value)
                    .map(ParamVal::Int)
                    .map_err(|err| E::custom(format!("integer parameter out of i64 range: {err}")))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                Ok(ParamVal::Str(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                Ok(ParamVal::Str(value))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element::<String>()? {
                    items.push(item);
                }
                Ok(ParamVal::StrList(items))
            }
        }

        deserializer.deserialize_any(ParamValVisitor)
    }
}

/// Monotonic capability-requirement expression AST.
///
/// Intentionally omits negation (`Not`) so widening an offer set never breaks
/// a previously satisfied requirement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapExpr {
    /// Leaf requirement naming one capability and optional narrowing parameters.
    Atom {
        /// Capability name registered in a [`ProviderRegistry`].
        cap: String,
        /// Scoped parameter bounds requested for `cap`.
        params: BTreeMap<String, ParamVal>,
    },
    /// Logical conjunction: every child must be satisfied and compatibly mergeable.
    /// An empty `AllOf([])` is trivially satisfied.
    AllOf(Vec<Self>),
    /// Logical disjunction with deterministic lowest-disclosure-risk selection.
    /// An empty `AnyOf([])` fails closed with [`ShortfallReason::EmptyChoice`].
    AnyOf(Vec<Self>),
    /// Strict left-to-right preference order: selects the first satisfiable child.
    /// An empty `Prefer([])` fails closed with [`ShortfallReason::EmptyChoice`].
    Prefer(Vec<Self>),
}

impl CapExpr {
    /// Construct a parameterless capability atom.
    #[must_use]
    pub fn atom(cap: impl Into<String>) -> Self {
        Self::Atom {
            cap: cap.into(),
            params: BTreeMap::new(),
        }
    }

    /// Construct a capability atom with scoped parameters.
    #[must_use]
    pub fn atom_with_params(cap: impl Into<String>, params: BTreeMap<String, ParamVal>) -> Self {
        Self::Atom {
            cap: cap.into(),
            params,
        }
    }

    /// Compute the maximum nesting depth (`1` for a single atom or empty combinator).
    #[must_use]
    pub fn depth(&self) -> usize {
        match self {
            Self::Atom { .. } => 1,
            Self::AllOf(items) | Self::AnyOf(items) | Self::Prefer(items) => {
                1 + items.iter().map(Self::depth).max().unwrap_or(0)
            }
        }
    }

    /// Count the total number of AST nodes in this expression tree.
    #[must_use]
    pub fn node_count(&self) -> usize {
        match self {
            Self::Atom { .. } => 1,
            Self::AllOf(items) | Self::AnyOf(items) | Self::Prefer(items) => {
                1 + items.iter().map(Self::node_count).sum::<usize>()
            }
        }
    }

    /// True when this node is a single leaf [`CapExpr::Atom`].
    #[must_use]
    pub const fn is_atom(&self) -> bool {
        matches!(self, Self::Atom { .. })
    }

    /// True when this expression is the trivially satisfied empty conjunction `AllOf([])`.
    #[must_use]
    pub fn is_trivial(&self) -> bool {
        matches!(self, Self::AllOf(items) if items.is_empty())
    }

    /// Deterministic sorted set of all leaf capability names referenced in this tree.
    #[must_use]
    pub fn referenced_caps(&self) -> BTreeSet<&str> {
        fn collect<'a>(expr: &'a CapExpr, out: &mut BTreeSet<&'a str>) {
            match expr {
                CapExpr::Atom { cap, .. } => {
                    out.insert(cap.as_str());
                }
                CapExpr::AllOf(items) | CapExpr::AnyOf(items) | CapExpr::Prefer(items) => {
                    for item in items {
                        collect(item, out);
                    }
                }
            }
        }
        let mut caps = BTreeSet::new();
        collect(self, &mut caps);
        caps
    }
}

/// Optional capability clause that degrades gracefully if unsatisfied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OptionalClause {
    /// Unique identifier for this optional feature within the document.
    pub id: String,
    /// Expression evaluated when attempting to grant this optional clause.
    pub expr: CapExpr,
    /// Optional human-readable degradation note shown when ungranted.
    pub degrade_note: Option<String>,
}

/// Versioned capability-requirements document for an app or world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CapRequirementsDoc {
    /// Schema version; must equal [`CAP_EXPR_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Required capability expression; if unsatisfied, pre-flight blocks.
    pub required: CapExpr,
    /// Optional capability clauses evaluated independently when `required` passes.
    pub optional: Vec<OptionalClause>,
}

/// Parse or structural validation error for a capability-requirements document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapExprParseError {
    /// Underlying TOML syntax or type error.
    TomlParse(String),
    /// Unsupported `schema_version`.
    UnsupportedSchemaVersion(u32),
    /// Missing or conflicting `cap` / `op` keys on an expression node.
    MalformedNode(String),
    /// Unrecognized combinator operator name.
    UnknownOperator(String),
    /// Required field was empty or whitespace-only.
    EmptyField(&'static str),
    /// Duplicate optional clause identifier.
    DuplicateOptionalId(String),
    /// Too many optional clauses (`> MAX_OPTIONAL_CLAUSES`).
    TooManyOptionalClauses {
        /// Number of optional clauses provided.
        count: usize,
        /// Maximum allowed.
        max: usize,
    },
    /// Expression depth exceeded [`MAX_EXPR_DEPTH`].
    DepthLimitExceeded {
        /// Observed depth.
        depth: usize,
        /// Maximum allowed.
        max: usize,
    },
    /// Total AST node count exceeded [`MAX_EXPR_NODES`].
    NodeLimitExceeded {
        /// Observed node count.
        nodes: usize,
        /// Maximum allowed.
        max: usize,
    },
}

impl fmt::Display for CapExprParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TomlParse(msg) => {
                write!(f, "failed to parse capability requirements TOML: {msg}")
            }
            Self::UnsupportedSchemaVersion(v) => {
                write!(
                    f,
                    "unsupported capability requirements schema_version {v} (expected {CAP_EXPR_SCHEMA_VERSION})"
                )
            }
            Self::MalformedNode(msg) => write!(f, "malformed capability expression node: {msg}"),
            Self::UnknownOperator(op) => {
                write!(
                    f,
                    "unknown capability expression operator `{op}` (expected all_of, any_of, or prefer)"
                )
            }
            Self::EmptyField(field) => write!(f, "required field `{field}` must not be empty"),
            Self::DuplicateOptionalId(id) => {
                write!(f, "duplicate optional capability clause id `{id}`")
            }
            Self::TooManyOptionalClauses { count, max } => {
                write!(f, "too many optional capability clauses ({count} > {max})")
            }
            Self::DepthLimitExceeded { depth, max } => {
                write!(
                    f,
                    "capability expression depth {depth} exceeds maximum {max}"
                )
            }
            Self::NodeLimitExceeded { nodes, max } => {
                write!(
                    f,
                    "capability expression node count {nodes} exceeds maximum {max}"
                )
            }
        }
    }
}

impl std::error::Error for CapExprParseError {}

/// Offered or ceiling capability set with optional per-capability parameter ceilings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CapOfferSet {
    /// Map from capability name to parameter ceilings for that capability.
    pub caps: BTreeMap<String, BTreeMap<String, ParamVal>>,
}

impl CapOfferSet {
    /// Construct an empty offer set.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            caps: BTreeMap::new(),
        }
    }

    /// Build an offer set granting the given capability names with no extra
    /// parameter ceiling overrides.
    #[must_use]
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut set = Self::new();
        for name in names {
            set.insert(name);
        }
        set
    }

    /// Build an offer set from owned capability names.
    #[must_use]
    pub fn from_owned_names(names: impl IntoIterator<Item = String>) -> Self {
        let mut set = Self::new();
        for name in names {
            set.caps.entry(name).or_default();
        }
        set
    }

    /// Offer a capability with empty parameter overrides (idempotent).
    pub fn insert(&mut self, cap: impl Into<String>) -> &mut Self {
        self.caps.entry(cap.into()).or_default();
        self
    }

    /// Offer a capability and set one parameter ceiling on it.
    #[must_use]
    pub fn with_param(
        mut self,
        cap: impl Into<String>,
        key: impl Into<String>,
        value: ParamVal,
    ) -> Self {
        self.caps
            .entry(cap.into())
            .or_default()
            .insert(key.into(), value);
        self
    }

    /// Return whether `cap` is present in this offer set.
    #[must_use]
    pub fn contains(&self, cap: &str) -> bool {
        self.caps.contains_key(cap)
    }

    /// Return parameter ceilings for `cap`, if `cap` is offered.
    #[must_use]
    pub fn params_for(&self, cap: &str) -> Option<&BTreeMap<String, ParamVal>> {
        self.caps.get(cap)
    }
}

impl From<&PlatformDeclaration> for CapOfferSet {
    fn from(declaration: &PlatformDeclaration) -> Self {
        Self::from_owned_names(declaration.offered_capabilities.iter().cloned())
    }
}

impl From<&OfferedSide> for CapOfferSet {
    fn from(offered: &OfferedSide) -> Self {
        Self::from_owned_names(offered.capabilities.iter().cloned())
    }
}

/// Evaluation inputs supplied by host/client pre-flight.
#[derive(Clone, Debug)]
pub struct EvalContext<'a> {
    /// Authoritative provider registry used to validate names and risk classes.
    pub registry: &'a ProviderRegistry,
    /// Host/server capability ceiling (including parameter ceilings).
    pub host_ceiling: &'a CapOfferSet,
    /// Client/platform capability offers (including parameter ceilings).
    pub client_offers: &'a CapOfferSet,
    /// Capabilities explicitly denied by the user policy.
    pub user_denied: &'a BTreeSet<String>,
    /// Release or app artifact digest bound into the deterministic agreement digest.
    pub release_digest: &'a str,
}

/// One granted capability with its narrowed parameter map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NarrowedCapGrant {
    /// Granted capability name.
    pub cap: String,
    /// Narrowed parameter map enforced by the runtime.
    pub params: BTreeMap<String, ParamVal>,
}

/// Resolution status of one [`OptionalClause`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalResolution {
    /// Identifier of the optional clause.
    pub id: String,
    /// Whether the optional clause was granted.
    pub granted: bool,
    /// Narrowed grants contributed by this optional clause when granted.
    pub grants: BTreeMap<String, NarrowedCapGrant>,
    /// Optional degradation note from the app manifest.
    pub degrade_note: Option<String>,
    /// Structured shortfall explaining why the clause was not granted, if any.
    pub shortfall: Option<ShortfallNode>,
}

/// Machine-readable reason why an atom or combinator failed to satisfy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortfallReason {
    /// Capability is absent from the registry, `"*"`, `"<unknown>"`, or `RegistryProbe`.
    UnknownCapability,
    /// Host ceiling does not offer this capability.
    NotOfferedByHost,
    /// Client/platform does not offer this capability.
    NotOfferedByClient,
    /// User policy explicitly denied this capability.
    DeniedByUser,
    /// Parameter key is not recognized for this capability.
    UnknownParameter,
    /// Parameter value has the wrong type or invalid format.
    InvalidParameterType,
    /// Requested parameter widens beyond host or client ceiling.
    ParamNarrowingViolation,
    /// Two branches of an `AllOf` requested incompatible parameters for the same capability.
    IncompatibleMerge,
    /// `AnyOf([])` or `Prefer([])` has no branches to satisfy.
    EmptyChoice,
    /// Expression depth exceeded [`MAX_EXPR_DEPTH`].
    DepthLimitExceeded,
    /// Total expression node count exceeded [`MAX_EXPR_NODES`].
    NodeLimitExceeded,
}

/// Structured shortfall tree describing why a capability expression failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShortfallNode {
    /// Failure at a specific capability atom or structural bound.
    Atom {
        /// Capability name (empty for combinator/document-level bounds).
        cap: String,
        /// Specific parameter key, if applicable.
        param: Option<String>,
        /// Machine-readable failure reason.
        reason: ShortfallReason,
        /// Human-readable explanation.
        detail: String,
    },
    /// One or more branches of an `AllOf` failed (or failed to merge).
    AllOfFailed {
        /// Child shortfalls in AST order.
        children: Vec<Self>,
    },
    /// Every branch of an `AnyOf` failed.
    AnyOfNoneMatched {
        /// Attempted branch shortfalls in AST order.
        attempted: Vec<Self>,
    },
    /// Every branch of a `Prefer` failed.
    PreferNoneMatched {
        /// Attempted branch shortfalls in AST order.
        attempted: Vec<Self>,
    },
}

/// Result of evaluating a [`CapRequirementsDoc`] against an [`EvalContext`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EvalOutcome {
    /// Required expression succeeded; optional clauses were resolved independently.
    Satisfied {
        /// Effective narrowed capability grants (required + granted optional clauses).
        granted: BTreeMap<String, NarrowedCapGrant>,
        /// Resolution record for every optional clause in declaration order.
        optional_status: Vec<OptionalResolution>,
        /// Deterministic SHA-256 agreement digest binding `release_digest`,
        /// `granted`, and `optional_status`.
        agreement_digest: [u8; 32],
    },
    /// Required expression could not be satisfied.
    Unsatisfied {
        /// Structured shortfall tree explaining all unmet requirements.
        shortfall: ShortfallNode,
    },
}

impl EvalOutcome {
    /// True iff the required expression was satisfied.
    #[must_use]
    pub const fn is_satisfied(&self) -> bool {
        matches!(self, Self::Satisfied { .. })
    }

    /// Lowercase hex encoding of `agreement_digest` when satisfied.
    #[must_use]
    pub fn agreement_digest_hex(&self) -> Option<String> {
        match self {
            Self::Satisfied {
                agreement_digest, ..
            } => Some(to_hex(agreement_digest)),
            Self::Unsatisfied { .. } => None,
        }
    }

    /// True when satisfied but at least one optional clause was not granted.
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        match self {
            Self::Satisfied {
                optional_status, ..
            } => optional_status.iter().any(|opt| !opt.granted),
            Self::Unsatisfied { .. } => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Strict TOML parsing and structural validation
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWrapper {
    capabilities: RawCapabilitiesSection,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCapabilitiesSection {
    requirements: RawRequirementsDoc,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRequirementsDoc {
    schema_version: u32,
    required: RawCapExpr,
    #[serde(default)]
    optional: Vec<RawOptionalClause>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOptionalClause {
    id: String,
    expr: RawCapExpr,
    #[serde(default)]
    degrade_note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCapExpr {
    #[serde(default)]
    cap: Option<String>,
    #[serde(default)]
    params: Option<BTreeMap<String, ParamVal>>,
    #[serde(default)]
    op: Option<String>,
    #[serde(default)]
    items: Option<Vec<Self>>,
}

impl RawCapExpr {
    fn into_expr(self) -> Result<CapExpr, CapExprParseError> {
        match (self.cap, self.op) {
            (Some(_), Some(_)) => Err(CapExprParseError::MalformedNode(
                "node must specify either `cap` or `op`, not both".to_owned(),
            )),
            (None, None) => Err(CapExprParseError::MalformedNode(
                "node must specify either `cap` or `op`".to_owned(),
            )),
            (Some(cap), None) => {
                if self.items.is_some() {
                    return Err(CapExprParseError::MalformedNode(
                        "`items` is not allowed on a capability atom (`cap`)".to_owned(),
                    ));
                }
                Ok(CapExpr::Atom {
                    cap,
                    params: self.params.unwrap_or_default(),
                })
            }
            (None, Some(op)) => {
                if self.params.is_some() {
                    return Err(CapExprParseError::MalformedNode(
                        "`params` is not allowed on a combinator (`op`)".to_owned(),
                    ));
                }
                let raw_items = self.items.ok_or_else(|| {
                    CapExprParseError::MalformedNode(format!(
                        "combinator `{op}` requires an `items` array"
                    ))
                })?;
                let mut items = Vec::with_capacity(raw_items.len());
                for item in raw_items {
                    items.push(item.into_expr()?);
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
}

/// Parse a capability-requirements TOML document.
///
/// Accepts either a wrapped `[capabilities.requirements]` document (as embedded
/// in Track D §3.2) or a standalone top-level document with `schema_version`,
/// `required`, and optional `optional` clauses. Unknown keys, ambiguous nodes,
/// invalid value types, and bound violations are rejected fail-closed.
pub fn parse_requirements_toml(input: &str) -> Result<CapRequirementsDoc, CapExprParseError> {
    let raw_table: toml::Table =
        toml::from_str(input).map_err(|err| CapExprParseError::TomlParse(err.to_string()))?;

    let raw_doc: RawRequirementsDoc = if raw_table.contains_key("capabilities") {
        let wrapped: RawWrapper =
            toml::from_str(input).map_err(|err| CapExprParseError::TomlParse(err.to_string()))?;
        wrapped.capabilities.requirements
    } else {
        toml::from_str(input).map_err(|err| CapExprParseError::TomlParse(err.to_string()))?
    };

    let required = raw_doc.required.into_expr()?;
    let mut optional = Vec::with_capacity(raw_doc.optional.len());
    for raw_opt in raw_doc.optional {
        optional.push(OptionalClause {
            id: raw_opt.id,
            expr: raw_opt.expr.into_expr()?,
            degrade_note: raw_opt.degrade_note,
        });
    }

    let doc = CapRequirementsDoc {
        schema_version: raw_doc.schema_version,
        required,
        optional,
    };
    validate_requirements_doc(&doc)?;
    Ok(doc)
}

/// Validate schema version, unique optional IDs, non-empty names, and AST
/// depth/node bounds on a [`CapRequirementsDoc`].
pub fn validate_requirements_doc(doc: &CapRequirementsDoc) -> Result<(), CapExprParseError> {
    if doc.schema_version != CAP_EXPR_SCHEMA_VERSION {
        return Err(CapExprParseError::UnsupportedSchemaVersion(
            doc.schema_version,
        ));
    }
    if doc.optional.len() > MAX_OPTIONAL_CLAUSES {
        return Err(CapExprParseError::TooManyOptionalClauses {
            count: doc.optional.len(),
            max: MAX_OPTIONAL_CLAUSES,
        });
    }

    let mut total_nodes = 0usize;
    validate_expr_bounds(&doc.required, 1, &mut total_nodes)?;

    let mut seen_ids = BTreeSet::new();
    for clause in &doc.optional {
        if clause.id.trim().is_empty() {
            return Err(CapExprParseError::EmptyField("optional.id"));
        }
        if !seen_ids.insert(clause.id.as_str()) {
            return Err(CapExprParseError::DuplicateOptionalId(clause.id.clone()));
        }
        validate_expr_bounds(&clause.expr, 1, &mut total_nodes)?;
    }
    Ok(())
}

fn validate_expr_bounds(
    expr: &CapExpr,
    depth: usize,
    total_nodes: &mut usize,
) -> Result<(), CapExprParseError> {
    if depth > MAX_EXPR_DEPTH {
        return Err(CapExprParseError::DepthLimitExceeded {
            depth,
            max: MAX_EXPR_DEPTH,
        });
    }
    *total_nodes = total_nodes.saturating_add(1);
    if *total_nodes > MAX_EXPR_NODES {
        return Err(CapExprParseError::NodeLimitExceeded {
            nodes: *total_nodes,
            max: MAX_EXPR_NODES,
        });
    }
    match expr {
        CapExpr::Atom { cap, .. } => {
            if cap.trim().is_empty() {
                return Err(CapExprParseError::EmptyField("cap"));
            }
        }
        CapExpr::AllOf(items) | CapExpr::AnyOf(items) | CapExpr::Prefer(items) => {
            for item in items {
                validate_expr_bounds(item, depth + 1, total_nodes)?;
            }
        }
    }
    Ok(())
}

/// Collect every capability name referenced anywhere in `expr`.
#[must_use]
pub fn collect_referenced_caps(expr: &CapExpr) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    collect_caps_into(expr, &mut out);
    out
}

fn collect_caps_into(expr: &CapExpr, out: &mut BTreeSet<String>) {
    match expr {
        CapExpr::Atom { cap, .. } => {
            out.insert(cap.clone());
        }
        CapExpr::AllOf(items) | CapExpr::AnyOf(items) | CapExpr::Prefer(items) => {
            for item in items {
                collect_caps_into(item, out);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic evaluation and scoped parameter narrowing
// ---------------------------------------------------------------------------

/// Evaluate a [`CapRequirementsDoc`] against `ctx`.
///
/// Pure and deterministic: the same inputs on client and host always produce
/// the exact same granted set, optional resolution list, and
/// `agreement_digest`.
#[must_use]
pub fn evaluate_requirements(doc: &CapRequirementsDoc, ctx: &EvalContext<'_>) -> EvalOutcome {
    if let Err(err) = validate_requirements_doc(doc) {
        let reason = match err {
            CapExprParseError::DepthLimitExceeded { .. } => ShortfallReason::DepthLimitExceeded,
            CapExprParseError::NodeLimitExceeded { .. } => ShortfallReason::NodeLimitExceeded,
            _ => ShortfallReason::InvalidParameterType,
        };
        return EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                cap: String::new(),
                param: None,
                reason,
                detail: err.to_string(),
            },
        };
    }

    let mut granted = match eval_expr(&doc.required, ctx) {
        Ok(grants) => grants,
        Err(shortfall) => return EvalOutcome::Unsatisfied { shortfall },
    };

    let mut optional_status = Vec::with_capacity(doc.optional.len());
    for clause in &doc.optional {
        match eval_expr(&clause.expr, ctx) {
            Ok(opt_grants) => {
                let mut merged_candidate = granted.clone();
                match merge_grant_maps(&mut merged_candidate, &opt_grants) {
                    Ok(()) => {
                        granted = merged_candidate;
                        optional_status.push(OptionalResolution {
                            id: clause.id.clone(),
                            granted: true,
                            grants: strip_eval_grants(opt_grants),
                            degrade_note: clause.degrade_note.clone(),
                            shortfall: None,
                        });
                    }
                    Err(shortfall) => {
                        optional_status.push(OptionalResolution {
                            id: clause.id.clone(),
                            granted: false,
                            grants: BTreeMap::new(),
                            degrade_note: clause.degrade_note.clone(),
                            shortfall: Some(shortfall),
                        });
                    }
                }
            }
            Err(shortfall) => {
                optional_status.push(OptionalResolution {
                    id: clause.id.clone(),
                    granted: false,
                    grants: BTreeMap::new(),
                    degrade_note: clause.degrade_note.clone(),
                    shortfall: Some(shortfall),
                });
            }
        }
    }

    let granted = strip_eval_grants(granted);
    let agreement_digest = compute_agreement_digest(ctx.release_digest, &granted, &optional_status);
    EvalOutcome::Satisfied {
        granted,
        optional_status,
        agreement_digest,
    }
}

#[derive(Clone, Debug)]
struct EvalGrant {
    grant: NarrowedCapGrant,
    explicit_params: BTreeSet<String>,
}

fn strip_eval_grants(grants: BTreeMap<String, EvalGrant>) -> BTreeMap<String, NarrowedCapGrant> {
    grants.into_iter().map(|(k, v)| (k, v.grant)).collect()
}

type AnyOfScore = (usize, usize, usize, usize);
type AnyOfCandidate = (AnyOfScore, BTreeMap<String, EvalGrant>);

fn eval_expr(
    expr: &CapExpr,
    ctx: &EvalContext<'_>,
) -> Result<BTreeMap<String, EvalGrant>, ShortfallNode> {
    match expr {
        CapExpr::Atom { cap, params } => {
            let grant = eval_atom(cap, params, ctx)?;
            let mut map = BTreeMap::new();
            map.insert(grant.grant.cap.clone(), grant);
            Ok(map)
        }
        CapExpr::AllOf(items) => {
            if items.is_empty() {
                return Ok(BTreeMap::new());
            }
            let mut succeeded = Vec::with_capacity(items.len());
            let mut failures = Vec::new();
            for item in items {
                match eval_expr(item, ctx) {
                    Ok(grants) => succeeded.push(grants),
                    Err(sf) => failures.push(sf),
                }
            }
            if !failures.is_empty() {
                return Err(ShortfallNode::AllOfFailed { children: failures });
            }
            let mut merged = BTreeMap::new();
            for branch in succeeded {
                if let Err(sf) = merge_grant_maps(&mut merged, &branch) {
                    return Err(ShortfallNode::AllOfFailed { children: vec![sf] });
                }
            }
            Ok(merged)
        }
        CapExpr::AnyOf(items) => {
            if items.is_empty() {
                return Err(ShortfallNode::Atom {
                    cap: String::new(),
                    param: None,
                    reason: ShortfallReason::EmptyChoice,
                    detail: "any_of has no branches".to_owned(),
                });
            }
            let mut candidates: Vec<AnyOfCandidate> = Vec::new();
            let mut attempted = Vec::new();
            let empty_opt = BTreeSet::new();
            for (idx, item) in items.iter().enumerate() {
                match eval_expr(item, ctx) {
                    Ok(grants) => {
                        let cap_names: BTreeSet<String> = grants.keys().cloned().collect();
                        let disclosure_count =
                            cap_diff::message_set(ctx.registry, &cap_names, &empty_opt).len();
                        let impure_count = cap_names
                            .iter()
                            .filter(|name| !ctx.registry.purity_for_name(name).is_pure())
                            .count();
                        let total_count = cap_names.len();
                        candidates
                            .push(((disclosure_count, impure_count, total_count, idx), grants));
                    }
                    Err(sf) => attempted.push(sf),
                }
            }
            if candidates.is_empty() {
                return Err(ShortfallNode::AnyOfNoneMatched { attempted });
            }
            candidates.sort_by_key(|(score, _)| *score);
            // `candidates` is non-empty by the check above.
            let Some((_, best)) = candidates.into_iter().next() else {
                return Err(ShortfallNode::AnyOfNoneMatched { attempted });
            };
            Ok(best)
        }
        CapExpr::Prefer(items) => {
            if items.is_empty() {
                return Err(ShortfallNode::Atom {
                    cap: String::new(),
                    param: None,
                    reason: ShortfallReason::EmptyChoice,
                    detail: "prefer has no branches".to_owned(),
                });
            }
            let mut attempted = Vec::new();
            for item in items {
                match eval_expr(item, ctx) {
                    Ok(grants) => return Ok(grants),
                    Err(sf) => attempted.push(sf),
                }
            }
            Err(ShortfallNode::PreferNoneMatched { attempted })
        }
    }
}

fn eval_atom(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    ctx: &EvalContext<'_>,
) -> Result<EvalGrant, ShortfallNode> {
    if cap == "*"
        || cap == UNKNOWN_CAP_USAGE_KEY
        || cap == TEST_PROBE_NAME
        || ctx.registry.get(cap).is_none()
    {
        return Err(atom_shortfall(
            cap,
            None,
            ShortfallReason::UnknownCapability,
            format!("capability `{cap}` is not a recognized production provider"),
        ));
    }

    if ctx.user_denied.contains(cap) {
        return Err(atom_shortfall(
            cap,
            None,
            ShortfallReason::DeniedByUser,
            format!("capability `{cap}` is denied by user policy"),
        ));
    }

    let Some(host_params) = ctx.host_ceiling.params_for(cap) else {
        return Err(atom_shortfall(
            cap,
            None,
            ShortfallReason::NotOfferedByHost,
            format!("capability `{cap}` is not offered by the host ceiling"),
        ));
    };

    let Some(client_params) = ctx.client_offers.params_for(cap) else {
        return Err(atom_shortfall(
            cap,
            None,
            ShortfallReason::NotOfferedByClient,
            format!("capability `{cap}` is not offered by the client platform"),
        ));
    };

    let narrowed = narrow_params(cap, requested, host_params, client_params)?;

    Ok(EvalGrant {
        grant: NarrowedCapGrant {
            cap: cap.to_owned(),
            params: narrowed,
        },
        explicit_params: requested.keys().cloned().collect(),
    })
}

fn narrow_params(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, ShortfallNode> {
    match cap {
        "http.fetch" => narrow_http_fetch(cap, requested, host_params, client_params),
        "time.tick" => narrow_time_tick(cap, requested, host_params, client_params),
        "fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped" => {
            narrow_fs(cap, requested, host_params, client_params)
        }
        "kv.get" | "kv.set" | "kv.delete" | "blob.get" | "blob.put" | "blob.delete" => {
            narrow_kv_or_blob(cap, requested, host_params, client_params)
        }
        _ => {
            if let Some(unknown_key) = requested.keys().next() {
                return Err(atom_shortfall(
                    cap,
                    Some(unknown_key.clone()),
                    ShortfallReason::UnknownParameter,
                    format!("parameter `{unknown_key}` is not recognized for capability `{cap}`"),
                ));
            }
            Ok(BTreeMap::new())
        }
    }
}

fn parse_ceiling_allow(
    cap: &str,
    ceiling: &BTreeMap<String, ParamVal>,
    side: &str,
) -> Result<Option<BTreeSet<String>>, ShortfallNode> {
    match ceiling.get("allow") {
        Some(ParamVal::StrList(entries)) => {
            let mut set = BTreeSet::new();
            for entry in entries {
                let canonical = validate_http_fetch_entry(entry).map_err(|err| {
                    atom_shortfall(
                        cap,
                        Some("allow".to_owned()),
                        ShortfallReason::InvalidParameterType,
                        format!("invalid {side} http.fetch allow entry `{entry}`: {err}"),
                    )
                })?;
                set.insert(canonical);
            }
            Ok(Some(set))
        }
        Some(_) => Err(atom_shortfall(
            cap,
            Some("allow".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("{side} `allow` must be a list of host strings"),
        )),
        None => Ok(None),
    }
}

fn validate_allow_against_ceiling(
    cap: &str,
    req_canonical: &BTreeSet<String>,
    ceiling_allow: Option<&BTreeSet<String>>,
    side: &str,
) -> Result<(), ShortfallNode> {
    let Some(allowed_set) = ceiling_allow else {
        return Err(atom_shortfall(
            cap,
            Some("allow".to_owned()),
            ShortfallReason::ParamNarrowingViolation,
            format!("{side} does not allow any http.fetch hosts"),
        ));
    };
    for host in req_canonical {
        if !allowed_set.contains(host) {
            return Err(atom_shortfall(
                cap,
                Some("allow".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("host `{host}` is outside {side} http.fetch allowlist"),
            ));
        }
    }
    Ok(())
}

fn parse_ceiling_methods(
    cap: &str,
    ceiling: &BTreeMap<String, ParamVal>,
    side: &str,
) -> Result<Option<BTreeSet<String>>, ShortfallNode> {
    match ceiling.get("methods") {
        Some(ParamVal::StrList(list)) => Ok(Some(parse_http_methods(cap, list, side)?)),
        Some(_) => Err(atom_shortfall(
            cap,
            Some("methods".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("{side} `methods` must be a list of HTTP method strings"),
        )),
        None => Ok(None),
    }
}

fn default_http_methods() -> BTreeSet<String> {
    ["GET".to_owned(), "HEAD".to_owned()].into_iter().collect()
}

fn narrow_http_fetch(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, ShortfallNode> {
    for key in requested.keys() {
        if !matches!(
            key.as_str(),
            "allow" | "methods" | "max_bytes" | "max_redirects" | "timeout_ms"
        ) {
            return Err(atom_shortfall(
                cap,
                Some(key.clone()),
                ShortfallReason::UnknownParameter,
                format!("unknown parameter `{key}` on `{cap}`"),
            ));
        }
    }

    let mut out = BTreeMap::new();

    // `allow`: canonical host[:port] entries validated via `http_fetch_url::validate_http_fetch_entry`.
    let host_allow = parse_ceiling_allow(cap, host_params, "host ceiling")?;
    let client_allow = parse_ceiling_allow(cap, client_params, "client offer")?;

    if let Some(req_val) = requested.get("allow") {
        let ParamVal::StrList(entries) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some("allow".to_owned()),
                ShortfallReason::InvalidParameterType,
                "`allow` must be a list of host strings".to_owned(),
            ));
        };
        let mut req_canonical = BTreeSet::new();
        for entry in entries {
            let canonical = validate_http_fetch_entry(entry).map_err(|err| {
                atom_shortfall(
                    cap,
                    Some("allow".to_owned()),
                    ShortfallReason::ParamNarrowingViolation,
                    format!("invalid http.fetch allow entry `{entry}`: {err}"),
                )
            })?;
            req_canonical.insert(canonical);
        }
        if !req_canonical.is_empty() {
            validate_allow_against_ceiling(
                cap,
                &req_canonical,
                host_allow.as_ref(),
                "host ceiling",
            )?;
            validate_allow_against_ceiling(
                cap,
                &req_canonical,
                client_allow.as_ref(),
                "client offer",
            )?;
        }
        out.insert(
            "allow".to_owned(),
            ParamVal::StrList(req_canonical.into_iter().collect()),
        );
    } else {
        match (host_allow, client_allow) {
            (Some(h), Some(c)) => {
                let inter: Vec<String> = h.intersection(&c).cloned().collect();
                if inter.is_empty() {
                    return Err(atom_shortfall(
                        cap,
                        Some("allow".to_owned()),
                        ShortfallReason::ParamNarrowingViolation,
                        "host ceiling and client offer have no common http.fetch allowlist hosts"
                            .to_owned(),
                    ));
                }
                out.insert("allow".to_owned(), ParamVal::StrList(inter));
            }
            (Some(_), None) => {
                return Err(atom_shortfall(
                    cap,
                    Some("allow".to_owned()),
                    ShortfallReason::ParamNarrowingViolation,
                    "client offer does not allow any http.fetch hosts".to_owned(),
                ));
            }
            (None, Some(_)) => {
                return Err(atom_shortfall(
                    cap,
                    Some("allow".to_owned()),
                    ShortfallReason::ParamNarrowingViolation,
                    "host ceiling does not allow any http.fetch hosts".to_owned(),
                ));
            }
            (None, None) => {}
        }
    }

    // `methods`: HTTP method allowlist narrowing.
    let host_methods = parse_ceiling_methods(cap, host_params, "host ceiling")?;
    let client_methods = parse_ceiling_methods(cap, client_params, "client offer")?;
    let any_ceiling_methods = host_methods.is_some() || client_methods.is_some();
    let eff_host_methods = host_methods.unwrap_or_else(default_http_methods);
    let eff_client_methods = client_methods.unwrap_or_else(default_http_methods);

    if let Some(req_val) = requested.get("methods") {
        let ParamVal::StrList(list) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some("methods".to_owned()),
                ShortfallReason::InvalidParameterType,
                "`methods` must be a list of HTTP method strings".to_owned(),
            ));
        };
        let req_methods = parse_http_methods(cap, list, "request")?;
        for m in &req_methods {
            if !eff_host_methods.contains(m) {
                return Err(atom_shortfall(
                    cap,
                    Some("methods".to_owned()),
                    ShortfallReason::ParamNarrowingViolation,
                    format!("HTTP method `{m}` is not permitted by host ceiling"),
                ));
            }
            if !eff_client_methods.contains(m) {
                return Err(atom_shortfall(
                    cap,
                    Some("methods".to_owned()),
                    ShortfallReason::ParamNarrowingViolation,
                    format!("HTTP method `{m}` is not permitted by client offer"),
                ));
            }
        }
        out.insert(
            "methods".to_owned(),
            ParamVal::StrList(req_methods.into_iter().collect()),
        );
    } else if any_ceiling_methods {
        let inter: Vec<String> = eff_host_methods
            .intersection(&eff_client_methods)
            .cloned()
            .collect();
        if inter.is_empty() {
            return Err(atom_shortfall(
                cap,
                Some("methods".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                "host ceiling and client offer have no common http.fetch methods".to_owned(),
            ));
        }
        out.insert("methods".to_owned(), ParamVal::StrList(inter));
    }

    narrow_upper_bound_int(
        cap,
        "max_bytes",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "max_redirects",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "timeout_ms",
        1,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;

    Ok(out)
}

fn parse_http_methods(
    cap: &str,
    list: &[String],
    label: &str,
) -> Result<BTreeSet<String>, ShortfallNode> {
    let mut set = BTreeSet::new();
    for raw in list {
        let upper = raw.to_ascii_uppercase();
        if !matches!(
            upper.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "PATCH" | "OPTIONS"
        ) {
            return Err(atom_shortfall(
                cap,
                Some("methods".to_owned()),
                ShortfallReason::InvalidParameterType,
                format!("unsupported HTTP method `{raw}` in {label}"),
            ));
        }
        set.insert(upper);
    }
    Ok(set)
}

fn narrow_time_tick(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, ShortfallNode> {
    for key in requested.keys() {
        if !matches!(key.as_str(), "min_interval_ms" | "max_timers") {
            return Err(atom_shortfall(
                cap,
                Some(key.clone()),
                ShortfallReason::UnknownParameter,
                format!("unknown parameter `{key}` on `{cap}`"),
            ));
        }
    }

    let mut out = BTreeMap::new();
    // CRITICAL direction: smaller `min_interval_ms` = faster ticking = WIDENING!
    narrow_lower_bound_int(
        cap,
        "min_interval_ms",
        1,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "max_timers",
        1,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    Ok(out)
}

fn parse_ceiling_fs_scope(
    cap: &str,
    ceiling: &BTreeMap<String, ParamVal>,
    side: &str,
) -> Result<Option<u8>, ShortfallNode> {
    match ceiling.get("scope") {
        Some(ParamVal::Str(s)) => Ok(Some(fs_scope_rank(cap, s, side)?)),
        Some(_) => Err(atom_shortfall(
            cap,
            Some("scope".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("{side} `scope` must be a string"),
        )),
        None => Ok(None),
    }
}

const fn fs_scope_name(rank: u8) -> &'static str {
    match rank {
        0 => "per-world-user",
        1 => "per-world",
        _ => "per-user",
    }
}

fn parse_ceiling_fs_mode(
    cap: &str,
    ceiling: &BTreeMap<String, ParamVal>,
    side: &str,
) -> Result<Option<u8>, ShortfallNode> {
    match ceiling.get("mode") {
        Some(ParamVal::Str(s)) => Ok(Some(fs_mode_rank(cap, s, side)?)),
        Some(_) => Err(atom_shortfall(
            cap,
            Some("mode".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("{side} `mode` must be a string"),
        )),
        None => Ok(None),
    }
}

const fn fs_mode_name(rank: u8) -> &'static str {
    match rank {
        0 => "ro",
        _ => "rw",
    }
}

fn narrow_fs(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, ShortfallNode> {
    for key in requested.keys() {
        if !matches!(key.as_str(), "scope" | "mode" | "max_bytes" | "max_files") {
            return Err(atom_shortfall(
                cap,
                Some(key.clone()),
                ShortfallReason::UnknownParameter,
                format!("unknown parameter `{key}` on `{cap}`"),
            ));
        }
    }

    let mut out = BTreeMap::new();

    // `scope`: per-world-user (0) <= per-world (1) <= per-user (2).
    let host_scope = parse_ceiling_fs_scope(cap, host_params, "host ceiling")?;
    let client_scope = parse_ceiling_fs_scope(cap, client_params, "client offer")?;
    let host_scope_rank = host_scope.unwrap_or(0);
    let client_scope_rank = client_scope.unwrap_or(0);

    if let Some(req_val) = requested.get("scope") {
        let ParamVal::Str(req_s) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some("scope".to_owned()),
                ShortfallReason::InvalidParameterType,
                "`scope` must be a string".to_owned(),
            ));
        };
        let req_rank = fs_scope_rank(cap, req_s, "request")?;
        if req_rank > host_scope_rank {
            return Err(atom_shortfall(
                cap,
                Some("scope".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("fs scope `{req_s}` widens beyond host ceiling"),
            ));
        }
        if req_rank > client_scope_rank {
            return Err(atom_shortfall(
                cap,
                Some("scope".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("fs scope `{req_s}` widens beyond client offer ceiling"),
            ));
        }
        out.insert("scope".to_owned(), ParamVal::Str(req_s.clone()));
    } else if host_scope.is_some() || client_scope.is_some() {
        let meet_rank = host_scope_rank.min(client_scope_rank);
        out.insert(
            "scope".to_owned(),
            ParamVal::Str(fs_scope_name(meet_rank).to_owned()),
        );
    }

    // `mode`: ro (0) <= rw (1). `fs.sandbox.read` is strictly read-only.
    let host_mode = parse_ceiling_fs_mode(cap, host_params, "host ceiling")?;
    let client_mode = parse_ceiling_fs_mode(cap, client_params, "client offer")?;
    let default_mode_rank = u8::from(cap != "fs.sandbox.read");
    let host_mode_rank = host_mode.map_or(default_mode_rank, |r| r.min(default_mode_rank));
    let client_mode_rank = client_mode.map_or(default_mode_rank, |r| r.min(default_mode_rank));

    if let Some(req_val) = requested.get("mode") {
        let ParamVal::Str(req_m) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some("mode".to_owned()),
                ShortfallReason::InvalidParameterType,
                "`mode` must be a string (`ro` or `rw`)".to_owned(),
            ));
        };
        let req_rank = fs_mode_rank(cap, req_m, "request")?;
        if req_rank > host_mode_rank {
            return Err(atom_shortfall(
                cap,
                Some("mode".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("fs mode `{req_m}` widens beyond host ceiling for `{cap}`"),
            ));
        }
        if req_rank > client_mode_rank {
            return Err(atom_shortfall(
                cap,
                Some("mode".to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("fs mode `{req_m}` widens beyond client offer ceiling for `{cap}`"),
            ));
        }
        out.insert("mode".to_owned(), ParamVal::Str(req_m.clone()));
    } else if host_mode.is_some() || client_mode.is_some() {
        let meet_rank = host_mode_rank.min(client_mode_rank);
        out.insert(
            "mode".to_owned(),
            ParamVal::Str(fs_mode_name(meet_rank).to_owned()),
        );
    }

    narrow_upper_bound_int(
        cap,
        "max_bytes",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "max_files",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    Ok(out)
}

fn fs_scope_rank(cap: &str, scope: &str, label: &str) -> Result<u8, ShortfallNode> {
    match scope {
        "per-world-user" => Ok(0),
        "per-world" => Ok(1),
        "per-user" => Ok(2),
        other => Err(atom_shortfall(
            cap,
            Some("scope".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!(
                "invalid fs scope `{other}` in {label} (expected per-world-user, per-world, or per-user)"
            ),
        )),
    }
}

fn fs_mode_rank(cap: &str, mode: &str, label: &str) -> Result<u8, ShortfallNode> {
    match mode {
        "ro" => Ok(0),
        "rw" => Ok(1),
        other => Err(atom_shortfall(
            cap,
            Some("mode".to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("invalid fs mode `{other}` in {label} (expected ro or rw)"),
        )),
    }
}

fn narrow_kv_or_blob(
    cap: &str,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, ShortfallNode> {
    for key in requested.keys() {
        if !matches!(key.as_str(), "max_bytes" | "max_keys" | "max_item_bytes") {
            return Err(atom_shortfall(
                cap,
                Some(key.clone()),
                ShortfallReason::UnknownParameter,
                format!("unknown parameter `{key}` on `{cap}`"),
            ));
        }
    }

    let mut out = BTreeMap::new();
    narrow_upper_bound_int(
        cap,
        "max_bytes",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "max_keys",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    narrow_upper_bound_int(
        cap,
        "max_item_bytes",
        0,
        requested,
        host_params,
        client_params,
        &mut out,
    )?;
    Ok(out)
}

fn parse_ceiling_int(
    cap: &str,
    key: &str,
    min_valid: i64,
    ceiling: &BTreeMap<String, ParamVal>,
    side: &str,
) -> Result<Option<i64>, ShortfallNode> {
    match ceiling.get(key) {
        Some(ParamVal::Int(v)) if *v >= min_valid => Ok(Some(*v)),
        Some(_) => Err(atom_shortfall(
            cap,
            Some(key.to_owned()),
            ShortfallReason::InvalidParameterType,
            format!("{side} `{key}` must be an integer >= {min_valid}"),
        )),
        None => Ok(None),
    }
}

fn narrow_upper_bound_int(
    cap: &str,
    key: &str,
    min_valid: i64,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
    out: &mut BTreeMap<String, ParamVal>,
) -> Result<(), ShortfallNode> {
    let host_ceil = parse_ceiling_int(cap, key, min_valid, host_params, "host ceiling")?;
    let client_ceil = parse_ceiling_int(cap, key, min_valid, client_params, "client offer")?;

    if let Some(req_val) = requested.get(key) {
        let ParamVal::Int(v) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::InvalidParameterType,
                format!("`{key}` must be an integer"),
            ));
        };
        if *v < min_valid {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::InvalidParameterType,
                format!("`{key}` must be >= {min_valid}"),
            ));
        }
        if let Some(h) = host_ceil
            && *v > h
        {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("`{key}`={v} exceeds host ceiling {h}"),
            ));
        }
        if let Some(c) = client_ceil
            && *v > c
        {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("`{key}`={v} exceeds client offer ceiling {c}"),
            ));
        }
        out.insert(key.to_owned(), ParamVal::Int(*v));
    } else {
        let meet = match (host_ceil, client_ceil) {
            (Some(h), Some(c)) => Some(h.min(c)),
            (Some(v), None) | (None, Some(v)) => Some(v),
            (None, None) => None,
        };
        if let Some(v) = meet {
            out.insert(key.to_owned(), ParamVal::Int(v));
        }
    }
    Ok(())
}

fn narrow_lower_bound_int(
    cap: &str,
    key: &str,
    min_valid: i64,
    requested: &BTreeMap<String, ParamVal>,
    host_params: &BTreeMap<String, ParamVal>,
    client_params: &BTreeMap<String, ParamVal>,
    out: &mut BTreeMap<String, ParamVal>,
) -> Result<(), ShortfallNode> {
    let host_ceil = parse_ceiling_int(cap, key, min_valid, host_params, "host ceiling")?;
    let client_ceil = parse_ceiling_int(cap, key, min_valid, client_params, "client offer")?;

    if let Some(req_val) = requested.get(key) {
        let ParamVal::Int(v) = req_val else {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::InvalidParameterType,
                format!("`{key}` must be an integer"),
            ));
        };
        if *v < min_valid {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::InvalidParameterType,
                format!("`{key}` must be >= {min_valid}"),
            ));
        }
        if let Some(h) = host_ceil
            && *v < h
        {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("`{key}`={v} is faster than host ceiling floor {h}"),
            ));
        }
        if let Some(c) = client_ceil
            && *v < c
        {
            return Err(atom_shortfall(
                cap,
                Some(key.to_owned()),
                ShortfallReason::ParamNarrowingViolation,
                format!("`{key}`={v} is faster than client offer floor {c}"),
            ));
        }
        out.insert(key.to_owned(), ParamVal::Int(*v));
    } else {
        let meet = match (host_ceil, client_ceil) {
            (Some(h), Some(c)) => Some(h.max(c)),
            (Some(v), None) | (None, Some(v)) => Some(v),
            (None, None) => None,
        };
        if let Some(v) = meet {
            out.insert(key.to_owned(), ParamVal::Int(v));
        }
    }
    Ok(())
}

fn merge_grant_maps(
    target: &mut BTreeMap<String, EvalGrant>,
    incoming: &BTreeMap<String, EvalGrant>,
) -> Result<(), ShortfallNode> {
    for (cap, inc_grant) in incoming {
        if let Some(existing) = target.get_mut(cap) {
            merge_single_grant(existing, inc_grant)?;
        } else {
            target.insert(cap.clone(), inc_grant.clone());
        }
    }
    Ok(())
}

fn merge_single_grant(existing: &mut EvalGrant, incoming: &EvalGrant) -> Result<(), ShortfallNode> {
    let cap = existing.grant.cap.clone();
    for (key, inc_val) in &incoming.grant.params {
        let inc_explicit = incoming.explicit_params.contains(key);
        match existing.grant.params.get(key) {
            None => {
                existing.grant.params.insert(key.clone(), inc_val.clone());
            }
            Some(cur_val) if cur_val == inc_val => {}
            Some(cur_val) => {
                let cur_explicit = existing.explicit_params.contains(key);
                if matches!(
                    (cap.as_str(), key.as_str()),
                    (
                        "fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped",
                        "scope"
                    )
                ) {
                    match (cur_explicit, inc_explicit) {
                        (true, false) => continue,
                        (false, true) => {
                            existing.grant.params.insert(key.clone(), inc_val.clone());
                            existing.explicit_params.insert(key.clone());
                            continue;
                        }
                        (true, true) | (false, false) => {}
                    }
                }
                let merged = merge_param_values(&cap, key, cur_val, inc_val)?;
                existing.grant.params.insert(key.clone(), merged);
            }
        }
        if inc_explicit {
            existing.explicit_params.insert(key.clone());
        }
    }
    Ok(())
}

fn merge_param_values(
    cap: &str,
    key: &str,
    a: &ParamVal,
    b: &ParamVal,
) -> Result<ParamVal, ShortfallNode> {
    match (cap, key, a, b) {
        ("http.fetch", "allow" | "methods", ParamVal::StrList(la), ParamVal::StrList(lb)) => {
            let mut union: BTreeSet<String> = la.iter().cloned().collect();
            union.extend(lb.iter().cloned());
            Ok(ParamVal::StrList(union.into_iter().collect()))
        }
        ("time.tick", "min_interval_ms", ParamVal::Int(ia), ParamVal::Int(ib)) => {
            // Faster of two already-validated intervals (both >= ceiling floor).
            Ok(ParamVal::Int((*ia).min(*ib)))
        }
        (
            "http.fetch",
            "max_bytes" | "max_redirects" | "timeout_ms",
            ParamVal::Int(ia),
            ParamVal::Int(ib),
        )
        | ("time.tick", "max_timers", ParamVal::Int(ia), ParamVal::Int(ib))
        | (
            "fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped",
            "max_bytes" | "max_files",
            ParamVal::Int(ia),
            ParamVal::Int(ib),
        )
        | (
            "kv.get" | "kv.set" | "kv.delete" | "blob.get" | "blob.put" | "blob.delete",
            "max_bytes" | "max_keys" | "max_item_bytes",
            ParamVal::Int(ia),
            ParamVal::Int(ib),
        ) => Ok(ParamVal::Int((*ia).max(*ib))),
        (
            "fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped",
            "mode",
            ParamVal::Str(ma),
            ParamVal::Str(mb),
        ) => {
            if ma == "rw" || mb == "rw" {
                Ok(ParamVal::Str("rw".to_owned()))
            } else {
                Ok(ParamVal::Str("ro".to_owned()))
            }
        }
        _ => Err(atom_shortfall(
            cap,
            Some(key.to_owned()),
            ShortfallReason::IncompatibleMerge,
            format!("conflicting values for `{cap}.{key}` across all_of branches"),
        )),
    }
}

fn atom_shortfall(
    cap: &str,
    param: Option<String>,
    reason: ShortfallReason,
    detail: String,
) -> ShortfallNode {
    ShortfallNode::Atom {
        cap: cap.to_owned(),
        param,
        reason,
        detail,
    }
}

// ---------------------------------------------------------------------------
// Deterministic canonical digest
// ---------------------------------------------------------------------------

fn compute_agreement_digest(
    release_digest: &str,
    granted: &BTreeMap<String, NarrowedCapGrant>,
    optional_status: &[OptionalResolution],
) -> [u8; 32] {
    let mut buf = Vec::new();
    write_bytes(&mut buf, AGREEMENT_DIGEST_DOMAIN);
    write_str(&mut buf, release_digest);

    write_len(&mut buf, granted.len());
    for (cap, grant) in granted {
        write_str(&mut buf, cap);
        write_params(&mut buf, &grant.params);
    }

    write_len(&mut buf, optional_status.len());
    for opt in optional_status {
        write_str(&mut buf, &opt.id);
        buf.push(u8::from(opt.granted));
        write_len(&mut buf, opt.grants.len());
        for (cap, grant) in &opt.grants {
            write_str(&mut buf, cap);
            write_params(&mut buf, &grant.params);
        }
    }

    let mut hasher = Sha256::new();
    hasher.update(&buf);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub(crate) fn write_len(buf: &mut Vec<u8>, len: usize) {
    let len_u32 = u32::try_from(len).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len_u32.to_be_bytes());
}

pub(crate) fn write_bytes(buf: &mut Vec<u8>, bytes: &[u8]) {
    write_len(buf, bytes.len());
    buf.extend_from_slice(bytes);
}

pub(crate) fn write_str(buf: &mut Vec<u8>, s: &str) {
    write_bytes(buf, s.as_bytes());
}

pub(crate) fn write_params(buf: &mut Vec<u8>, params: &BTreeMap<String, ParamVal>) {
    write_len(buf, params.len());
    for (k, v) in params {
        write_str(buf, k);
        match v {
            ParamVal::Str(s) => {
                buf.push(1);
                write_str(buf, s);
            }
            ParamVal::Int(i) => {
                buf.push(2);
                buf.extend_from_slice(&i.to_be_bytes());
            }
            ParamVal::Bool(b) => {
                buf.push(3);
                buf.push(u8::from(*b));
            }
            ParamVal::StrList(list) => {
                buf.push(4);
                write_len(buf, list.len());
                for item in list {
                    write_str(buf, item);
                }
            }
        }
    }
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_caps::PROVIDER_REGISTRY;

    fn ctx_with<'a>(
        host: &'a CapOfferSet,
        client: &'a CapOfferSet,
        denied: &'a BTreeSet<String>,
    ) -> EvalContext<'a> {
        EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: host,
            client_offers: client,
            user_denied: denied,
            release_digest: "sha256:test-release-01",
        }
    }

    #[test]
    fn parse_wrapped_and_top_level_toml_documents() {
        let wrapped = r#"
[capabilities.requirements]
schema_version = 1
required = { op = "all_of", items = [
    { cap = "Screen" },
    { op = "prefer", items = [
        { cap = "http.fetch", params = { allow = ["api.example.com"], methods = ["GET"], max_bytes = 65536 } },
        { cap = "kv.get", params = { max_bytes = 4096 } }
    ]}
]}

[[capabilities.requirements.optional]]
id = "notifications"
degrade_note = "Notifications disabled on this host."
expr = { cap = "notify" }
"#;
        let doc = parse_requirements_toml(wrapped).unwrap();
        assert_eq!(doc.schema_version, 1);
        assert_eq!(doc.optional.len(), 1);
        assert_eq!(doc.optional[0].id, "notifications");

        let direct = r#"
schema_version = 1
required = { op = "all_of", items = [] }
"#;
        let pure_doc = parse_requirements_toml(direct).unwrap();
        assert_eq!(pure_doc.required, CapExpr::AllOf(vec![]));
    }

    #[test]
    fn rejects_ambiguous_and_unknown_field_nodes() {
        let ambiguous = r#"
schema_version = 1
required = { cap = "Screen", op = "all_of", items = [] }
"#;
        assert!(matches!(
            parse_requirements_toml(ambiguous),
            Err(CapExprParseError::MalformedNode(_))
        ));

        let unknown_key = r#"
schema_version = 1
required = { cap = "Screen", extra = true }
"#;
        assert!(matches!(
            parse_requirements_toml(unknown_key),
            Err(CapExprParseError::TomlParse(_))
        ));
    }

    #[test]
    fn empty_all_of_trivially_satisfied_while_empty_choices_fail_closed() {
        let offers = CapOfferSet::new();
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        let doc_all = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![]),
            optional: vec![],
        };
        assert!(evaluate_requirements(&doc_all, &ctx).is_satisfied());

        let doc_any = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AnyOf(vec![]),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_any, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::EmptyChoice,
                    ..
                }
            }
        ));

        let doc_pref = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Prefer(vec![]),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_pref, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::EmptyChoice,
                    ..
                }
            }
        ));
    }

    #[test]
    fn any_of_breaks_ties_by_lowest_disclosure_risk() {
        let offers = CapOfferSet::from_names(["http.fetch", "layout.inspect.page", "Screen"]);
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        // Even though `http.fetch` appears first, `Screen` has 0 disclosure classes and is pure.
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AnyOf(vec![
                CapExpr::atom("http.fetch"),
                CapExpr::atom("layout.inspect.page"),
                CapExpr::atom("Screen"),
            ]),
            optional: vec![],
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        match outcome {
            EvalOutcome::Satisfied { granted, .. } => {
                assert!(granted.contains_key("Screen"));
                assert_eq!(granted.len(), 1);
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }
    }

    #[test]
    fn prefer_respects_strict_left_to_right_order() {
        let offers = CapOfferSet::from_names(["kv.get", "Screen"]);
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        // `kv.get` is first in `Prefer` so it wins even though `Screen` has lower risk.
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Prefer(vec![CapExpr::atom("kv.get"), CapExpr::atom("Screen")]),
            optional: vec![],
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        match outcome {
            EvalOutcome::Satisfied { granted, .. } => {
                assert!(granted.contains_key("kv.get"));
                assert!(!granted.contains_key("Screen"));
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }
    }

    #[test]
    fn time_tick_rejects_faster_than_floor_interval() {
        let offers = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(100))
            .with_param("time.tick", "max_timers", ParamVal::Int(4));
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        let mut fast_params = BTreeMap::new();
        fast_params.insert("min_interval_ms".to_owned(), ParamVal::Int(50));
        let doc_fast = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.tick", fast_params),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_fast, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));

        let mut slow_params = BTreeMap::new();
        slow_params.insert("min_interval_ms".to_owned(), ParamVal::Int(250));
        let doc_slow = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.tick", slow_params),
            optional: vec![],
        };
        assert!(evaluate_requirements(&doc_slow, &ctx).is_satisfied());
    }

    #[test]
    fn http_fetch_rejects_wildcards_userinfo_and_unlisted_hosts() {
        let offers = CapOfferSet::new()
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["api.example.com".to_owned()]),
            )
            .with_param(
                "http.fetch",
                "methods",
                ParamVal::StrList(vec!["GET".to_owned()]),
            )
            .with_param("http.fetch", "max_bytes", ParamVal::Int(1024));
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        for bad_host in [
            "*.example.com",
            "https://api.example.com",
            "user@api.example.com",
            "evil.example.com",
            "api.example.com:99999",
        ] {
            let mut params = BTreeMap::new();
            params.insert(
                "allow".to_owned(),
                ParamVal::StrList(vec![bad_host.to_owned()]),
            );
            let doc = CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::atom_with_params("http.fetch", params),
                optional: vec![],
            };
            assert!(
                !evaluate_requirements(&doc, &ctx).is_satisfied(),
                "expected `{bad_host}` to be refused"
            );
        }

        // Canonical uppercase + trailing dot matches `api.example.com`!
        let mut ok_params = BTreeMap::new();
        ok_params.insert(
            "allow".to_owned(),
            ParamVal::StrList(vec!["API.EXAMPLE.COM.".to_owned()]),
        );
        ok_params.insert("max_bytes".to_owned(), ParamVal::Int(512));
        let doc_ok = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("http.fetch", ok_params),
            optional: vec![],
        };
        assert!(evaluate_requirements(&doc_ok, &ctx).is_satisfied());
    }

    #[test]
    fn unknown_wildcard_and_test_probe_always_fail_closed() {
        let offers = CapOfferSet::from_names(["*", "<unknown>", "RegistryProbe", "fake.cap"]);
        let denied = BTreeSet::new();
        let ctx = ctx_with(&offers, &offers, &denied);

        for bad in ["*", "<unknown>", "RegistryProbe", "fake.cap"] {
            let doc = CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::atom(bad),
                optional: vec![],
            };
            assert!(matches!(
                evaluate_requirements(&doc, &ctx),
                EvalOutcome::Unsatisfied {
                    shortfall: ShortfallNode::Atom {
                        reason: ShortfallReason::UnknownCapability,
                        ..
                    }
                }
            ));
        }
    }

    #[test]
    fn depth_and_node_bounds_rejected() {
        let mut deep = CapExpr::atom("Screen");
        for _ in 0..MAX_EXPR_DEPTH {
            deep = CapExpr::AllOf(vec![deep]);
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: deep,
            optional: vec![],
        };
        assert!(matches!(
            validate_requirements_doc(&doc),
            Err(CapExprParseError::DepthLimitExceeded { .. })
        ));

        let wide = CapExpr::AllOf(
            (0..=MAX_EXPR_NODES)
                .map(|_| CapExpr::atom("Screen"))
                .collect(),
        );
        let doc_wide = CapRequirementsDoc {
            schema_version: 1,
            required: wide,
            optional: vec![],
        };
        assert!(matches!(
            validate_requirements_doc(&doc_wide),
            Err(CapExprParseError::NodeLimitExceeded { .. })
        ));
    }

    #[test]
    fn asymmetric_time_tick_meet_is_monotonic_and_symmetric() {
        let denied = BTreeSet::new();
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("time.tick"),
            optional: vec![],
        };

        let host_100 = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(100))
            .with_param("time.tick", "max_timers", ParamVal::Int(8));
        let host_50 = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(50))
            .with_param("time.tick", "max_timers", ParamVal::Int(12));
        let client_100 = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(100))
            .with_param("time.tick", "max_timers", ParamVal::Int(4));
        let host_unconstrained = CapOfferSet::from_names(["time.tick"]);

        // Baseline (100, 100)
        assert!(
            evaluate_requirements(&doc, &ctx_with(&host_100, &client_100, &denied)).is_satisfied()
        );

        // Widened host (50, 100) vs swapped (100, 50)
        let out_wide = evaluate_requirements(&doc, &ctx_with(&host_50, &client_100, &denied));
        let out_swap = evaluate_requirements(&doc, &ctx_with(&client_100, &host_50, &denied));
        assert_eq!(
            out_wide.agreement_digest_hex(),
            out_swap.agreement_digest_hex()
        );
        match out_wide {
            EvalOutcome::Satisfied { granted, .. } => {
                let tick = &granted["time.tick"];
                assert_eq!(
                    tick.params.get("min_interval_ms"),
                    Some(&ParamVal::Int(100))
                );
                assert_eq!(tick.params.get("max_timers"), Some(&ParamVal::Int(4)));
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // Unconstrained host (None, 100)
        let out_unconstrained =
            evaluate_requirements(&doc, &ctx_with(&host_unconstrained, &client_100, &denied));
        match out_unconstrained {
            EvalOutcome::Satisfied { granted, .. } => {
                let tick = &granted["time.tick"];
                assert_eq!(
                    tick.params.get("min_interval_ms"),
                    Some(&ParamVal::Int(100))
                );
                assert_eq!(tick.params.get("max_timers"), Some(&ParamVal::Int(4)));
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // Explicit min_interval_ms=75 under (host=50, client=100) fails closed
        let mut fast_req = BTreeMap::new();
        fast_req.insert("min_interval_ms".to_owned(), ParamVal::Int(75));
        let doc_fast = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.tick", fast_req),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_fast, &ctx_with(&host_50, &client_100, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));

        // Explicit max_timers=6 under (host=8, client=4) fails closed
        let mut timers_req = BTreeMap::new();
        timers_req.insert("max_timers".to_owned(), ParamVal::Int(6));
        let doc_timers = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.tick", timers_req),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_timers, &ctx_with(&host_100, &client_100, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));
    }

    #[test]
    fn asymmetric_http_fetch_meet_intersects_allow_and_methods_and_fails_closed() {
        let denied = BTreeSet::new();
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("http.fetch"),
            optional: vec![],
        };

        let host = CapOfferSet::new()
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["a.example.com".to_owned(), "b.example.com".to_owned()]),
            )
            .with_param(
                "http.fetch",
                "methods",
                ParamVal::StrList(vec!["GET".to_owned(), "POST".to_owned()]),
            )
            .with_param("http.fetch", "max_bytes", ParamVal::Int(65536))
            .with_param("http.fetch", "max_redirects", ParamVal::Int(5))
            .with_param("http.fetch", "timeout_ms", ParamVal::Int(10_000));
        let client = CapOfferSet::new()
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["a.example.com".to_owned()]),
            )
            .with_param(
                "http.fetch",
                "methods",
                ParamVal::StrList(vec!["GET".to_owned(), "HEAD".to_owned()]),
            )
            .with_param("http.fetch", "max_bytes", ParamVal::Int(16384))
            .with_param("http.fetch", "max_redirects", ParamVal::Int(2))
            .with_param("http.fetch", "timeout_ms", ParamVal::Int(5000));

        let out_hc = evaluate_requirements(&doc, &ctx_with(&host, &client, &denied));
        let out_ch = evaluate_requirements(&doc, &ctx_with(&client, &host, &denied));
        assert_eq!(out_hc.agreement_digest_hex(), out_ch.agreement_digest_hex());
        match (out_hc, out_ch) {
            (
                EvalOutcome::Satisfied { granted: g_hc, .. },
                EvalOutcome::Satisfied { granted: g_ch, .. },
            ) => {
                assert_eq!(g_hc, g_ch);
                let fetch = &g_hc["http.fetch"];
                assert_eq!(
                    fetch.params.get("allow"),
                    Some(&ParamVal::StrList(vec!["a.example.com".to_owned()]))
                );
                assert_eq!(
                    fetch.params.get("methods"),
                    Some(&ParamVal::StrList(vec!["GET".to_owned()]))
                );
                assert_eq!(fetch.params.get("max_bytes"), Some(&ParamVal::Int(16384)));
                assert_eq!(fetch.params.get("max_redirects"), Some(&ParamVal::Int(2)));
                assert_eq!(fetch.params.get("timeout_ms"), Some(&ParamVal::Int(5000)));
            }
            other => panic!("expected both orientations satisfied: {other:?}"),
        }

        // Disjoint allowlists fail closed
        let host_a = CapOfferSet::new().with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["a.example.com".to_owned()]),
        );
        let client_b = CapOfferSet::new().with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["b.example.com".to_owned()]),
        );
        assert!(matches!(
            evaluate_requirements(&doc, &ctx_with(&host_a, &client_b, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));

        // One-sided allowlist fails closed symmetrically
        let no_params = CapOfferSet::from_names(["http.fetch"]);
        assert!(matches!(
            evaluate_requirements(&doc, &ctx_with(&host_a, &no_params, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));
        assert!(matches!(
            evaluate_requirements(&doc, &ctx_with(&no_params, &host_a, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));

        // Disjoint methods fail closed (both explicit and vs default GET/HEAD)
        let host_post = CapOfferSet::new().with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["POST".to_owned()]),
        );
        let client_get = CapOfferSet::new().with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["GET".to_owned()]),
        );
        assert!(matches!(
            evaluate_requirements(&doc, &ctx_with(&host_post, &client_get, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));
        assert!(matches!(
            evaluate_requirements(&doc, &ctx_with(&host_post, &no_params, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));

        // Explicit request for host-only allowlist member rejected against client
        let mut req_b = BTreeMap::new();
        req_b.insert(
            "allow".to_owned(),
            ParamVal::StrList(vec!["b.example.com".to_owned()]),
        );
        let doc_b = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("http.fetch", req_b),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_b, &ctx_with(&host, &client, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));
    }

    #[test]
    fn asymmetric_fs_and_kv_blob_meet_and_all_of_omitted_scope_monotonicity() {
        let denied = BTreeSet::new();

        // Asymmetric fs.sandbox.write meet & symmetry
        let host_fs = CapOfferSet::new()
            .with_param(
                "fs.sandbox.write",
                "scope",
                ParamVal::Str("per-user".to_owned()),
            )
            .with_param("fs.sandbox.write", "mode", ParamVal::Str("rw".to_owned()))
            .with_param("fs.sandbox.write", "max_bytes", ParamVal::Int(1000))
            .with_param("fs.sandbox.write", "max_files", ParamVal::Int(10));
        let client_fs = CapOfferSet::new()
            .with_param(
                "fs.sandbox.write",
                "scope",
                ParamVal::Str("per-world".to_owned()),
            )
            .with_param("fs.sandbox.write", "mode", ParamVal::Str("ro".to_owned()))
            .with_param("fs.sandbox.write", "max_bytes", ParamVal::Int(500))
            .with_param("fs.sandbox.write", "max_files", ParamVal::Int(20));

        let doc_fs = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("fs.sandbox.write"),
            optional: vec![],
        };
        let out_hc = evaluate_requirements(&doc_fs, &ctx_with(&host_fs, &client_fs, &denied));
        let out_ch = evaluate_requirements(&doc_fs, &ctx_with(&client_fs, &host_fs, &denied));
        assert_eq!(out_hc.agreement_digest_hex(), out_ch.agreement_digest_hex());
        match out_hc {
            EvalOutcome::Satisfied { granted, .. } => {
                let g = &granted["fs.sandbox.write"];
                assert_eq!(
                    g.params.get("scope"),
                    Some(&ParamVal::Str("per-world".to_owned()))
                );
                assert_eq!(g.params.get("mode"), Some(&ParamVal::Str("ro".to_owned())));
                assert_eq!(g.params.get("max_bytes"), Some(&ParamVal::Int(500)));
                assert_eq!(g.params.get("max_files"), Some(&ParamVal::Int(10)));
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // One-sided scope with omitted other side fails closed to per-world-user
        let host_per_user = CapOfferSet::new().with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        );
        let client_empty = CapOfferSet::from_names(["fs.sandbox.write"]);
        match evaluate_requirements(&doc_fs, &ctx_with(&host_per_user, &client_empty, &denied)) {
            EvalOutcome::Satisfied { granted, .. } => {
                assert_eq!(
                    granted["fs.sandbox.write"].params.get("scope"),
                    Some(&ParamVal::Str("per-world-user".to_owned()))
                );
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // fs.sandbox.read caps mode to ro even if ceiling states rw
        let host_read_rw = CapOfferSet::new().with_param(
            "fs.sandbox.read",
            "mode",
            ParamVal::Str("rw".to_owned()),
        );
        let client_read_empty = CapOfferSet::from_names(["fs.sandbox.read"]);
        let doc_read = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("fs.sandbox.read"),
            optional: vec![],
        };
        match evaluate_requirements(
            &doc_read,
            &ctx_with(&host_read_rw, &client_read_empty, &denied),
        ) {
            EvalOutcome::Satisfied { granted, .. } => {
                assert_eq!(
                    granted["fs.sandbox.read"].params.get("mode"),
                    Some(&ParamVal::Str("ro".to_owned()))
                );
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // AllOf combining omitted-scope atom and explicit per-world atom stays monotonic
        // when ceilings widen from per-world to per-user
        let mut explicit_world = BTreeMap::new();
        explicit_world.insert("scope".to_owned(), ParamVal::Str("per-world".to_owned()));
        let doc_all_of_omitted = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom("fs.sandbox.write"),
                CapExpr::atom_with_params("fs.sandbox.write", explicit_world.clone()),
            ]),
            optional: vec![],
        };
        let ceil_world = CapOfferSet::new().with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-world".to_owned()),
        );
        let ceil_user = CapOfferSet::new().with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        );
        assert!(
            evaluate_requirements(
                &doc_all_of_omitted,
                &ctx_with(&ceil_world, &ceil_world, &denied)
            )
            .is_satisfied()
        );
        match evaluate_requirements(
            &doc_all_of_omitted,
            &ctx_with(&ceil_user, &ceil_user, &denied),
        ) {
            EvalOutcome::Satisfied { granted, .. } => {
                assert_eq!(
                    granted["fs.sandbox.write"].params.get("scope"),
                    Some(&ParamVal::Str("per-world".to_owned()))
                );
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        // Explicit conflicting AllOf scopes still fail closed with IncompatibleMerge
        let mut explicit_wu = BTreeMap::new();
        explicit_wu.insert(
            "scope".to_owned(),
            ParamVal::Str("per-world-user".to_owned()),
        );
        let doc_conflict = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params("fs.sandbox.write", explicit_wu),
                CapExpr::atom_with_params("fs.sandbox.write", explicit_world),
            ]),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_conflict, &ctx_with(&ceil_user, &ceil_user, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::AllOfFailed { .. }
            }
        ));

        // kv.set and blob.put symmetric min meet & explicit fail-closed
        let host_kv = CapOfferSet::new()
            .with_param("kv.set", "max_bytes", ParamVal::Int(4096))
            .with_param("kv.set", "max_keys", ParamVal::Int(100))
            .with_param("kv.set", "max_item_bytes", ParamVal::Int(512))
            .with_param("blob.put", "max_bytes", ParamVal::Int(1_000_000))
            .with_param("blob.put", "max_keys", ParamVal::Int(50))
            .with_param("blob.put", "max_item_bytes", ParamVal::Int(65536));
        let client_kv = CapOfferSet::new()
            .with_param("kv.set", "max_bytes", ParamVal::Int(8192))
            .with_param("kv.set", "max_keys", ParamVal::Int(40))
            .with_param("kv.set", "max_item_bytes", ParamVal::Int(256))
            .with_param("blob.put", "max_bytes", ParamVal::Int(500_000))
            .with_param("blob.put", "max_keys", ParamVal::Int(80))
            .with_param("blob.put", "max_item_bytes", ParamVal::Int(32768));
        let doc_kv_blob = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![CapExpr::atom("kv.set"), CapExpr::atom("blob.put")]),
            optional: vec![],
        };
        let kv_hc = evaluate_requirements(&doc_kv_blob, &ctx_with(&host_kv, &client_kv, &denied));
        let kv_ch = evaluate_requirements(&doc_kv_blob, &ctx_with(&client_kv, &host_kv, &denied));
        assert_eq!(kv_hc.agreement_digest_hex(), kv_ch.agreement_digest_hex());
        match kv_hc {
            EvalOutcome::Satisfied { granted, .. } => {
                let kv = &granted["kv.set"];
                assert_eq!(kv.params.get("max_bytes"), Some(&ParamVal::Int(4096)));
                assert_eq!(kv.params.get("max_keys"), Some(&ParamVal::Int(40)));
                assert_eq!(kv.params.get("max_item_bytes"), Some(&ParamVal::Int(256)));
                let blob = &granted["blob.put"];
                assert_eq!(blob.params.get("max_bytes"), Some(&ParamVal::Int(500_000)));
                assert_eq!(blob.params.get("max_keys"), Some(&ParamVal::Int(50)));
                assert_eq!(
                    blob.params.get("max_item_bytes"),
                    Some(&ParamVal::Int(32768))
                );
            }
            EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected shortfall: {shortfall:?}"),
        }

        let mut kv_over = BTreeMap::new();
        kv_over.insert("max_keys".to_owned(), ParamVal::Int(60));
        let doc_kv_over = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("kv.set", kv_over),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc_kv_over, &ctx_with(&host_kv, &client_kv, &denied)),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::ParamNarrowingViolation,
                    ..
                }
            }
        ));
    }

    #[test]
    fn param_val_accessors_and_cap_expr_ast_helpers() {
        let s = ParamVal::Str("hello".to_owned());
        assert_eq!(s.as_str(), Some("hello"));
        assert_eq!(s.as_i64(), None);
        assert_eq!(s.type_name(), "string");

        let i = ParamVal::Int(42);
        assert_eq!(i.as_i64(), Some(42));
        assert_eq!(i.as_bool(), None);
        assert_eq!(i.type_name(), "integer");

        let b = ParamVal::Bool(true);
        assert_eq!(b.as_bool(), Some(true));
        assert_eq!(b.type_name(), "boolean");

        let l = ParamVal::StrList(vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(l.as_str_list().map(<[String]>::len), Some(2));
        assert_eq!(l.type_name(), "string_list");

        let trivial = CapExpr::AllOf(vec![]);
        assert!(trivial.is_trivial());
        assert!(!trivial.is_atom());
        assert!(trivial.referenced_caps().is_empty());

        let atom = CapExpr::atom("kv.get");
        assert!(atom.is_atom());
        assert!(!atom.is_trivial());

        let tree = CapExpr::AllOf(vec![
            CapExpr::atom("kv.get"),
            CapExpr::AnyOf(vec![
                CapExpr::atom("chat.say"),
                CapExpr::Prefer(vec![CapExpr::atom("kv.get"), CapExpr::atom("notify")]),
            ]),
        ]);
        let caps: Vec<&str> = tree.referenced_caps().into_iter().collect();
        assert_eq!(caps, vec!["chat.say", "kv.get", "notify"]);
    }
}
