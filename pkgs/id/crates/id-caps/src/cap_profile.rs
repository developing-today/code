//! Typed capability profiles for Roc apps (#26114, IDEA-0608).
//!
//! A [`CapRequirementsDoc`] names capabilities as plain strings, so a
//! misspelled name used to survive parsing and surface later as a refusal.
//! [`TypedCapProfile`] is checked once, at the boundary: every name must be a
//! provider in [`PROVIDER_REGISTRY`], and each becomes a [`CapName`] that can
//! only be obtained from the registry. Code after the boundary works with
//! `CapName` and never compares raw strings. The TOML and JSON forms of the
//! document do not change; [`TypedCapProfile::to_doc`] gives back the same
//! document.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::cap_expr::{
    CapExpr, CapExprParseError, CapRequirementsDoc, OptionalClause, ParamVal,
    parse_requirements_toml, validate_requirements_doc,
};
use crate::world_caps::{PROVIDER_REGISTRY, ProviderManifest};

/// The registry's test-only provider. It is registered only with the
/// `test-provider` feature, and never names a capability an app may request.
const TEST_PROBE: &str = "RegistryProbe";

/// A capability name declared by [`PROVIDER_REGISTRY`].
///
/// The only constructor is [`CapName::parse`], which looks the name up in the
/// registry, so holding a `CapName` proves the name is real. Equality,
/// ordering and hashing follow the name text, the same order the string sets
/// used.
#[derive(Clone, Copy)]
pub struct CapName(&'static ProviderManifest);

impl CapName {
    /// Look `name` up in the registry.
    ///
    /// The registry's test-only probe, the `"*"` wildcard and the
    /// `"<unknown>"` marker never name a capability an app may request.
    pub fn parse(name: &str) -> Result<Self, CapProfileError> {
        if name == TEST_PROBE {
            return Err(CapProfileError::TestOnlyCapability);
        }
        PROVIDER_REGISTRY
            .get(name)
            .map(Self)
            .ok_or_else(|| CapProfileError::UnknownCapability {
                name: name.to_owned(),
            })
    }

    /// The registered name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0.name
    }

    /// The provider manifest behind this name.
    #[must_use]
    pub const fn manifest(self) -> &'static ProviderManifest {
        self.0
    }
}

impl PartialEq for CapName {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for CapName {}

impl PartialOrd for CapName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CapName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::hash::Hash for CapName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Debug for CapName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "CapName({:?})", self.as_str())
    }
}

impl fmt::Display for CapName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why a document could not become a typed profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapProfileError {
    /// The document failed parsing or structural validation.
    Document(CapExprParseError),
    /// A name is not a provider in the registry. Carries the name as written.
    UnknownCapability {
        /// The name exactly as the document spelled it.
        name: String,
    },
    /// The registry's test-only probe was named.
    TestOnlyCapability,
}

impl fmt::Display for CapProfileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(formatter, "{error}"),
            Self::UnknownCapability { name } => {
                write!(formatter, "unknown capability `{name}`")
            }
            Self::TestOnlyCapability => write!(
                formatter,
                "test-only capability `{TEST_PROBE}` cannot be requested"
            ),
        }
    }
}

impl std::error::Error for CapProfileError {}

impl From<CapExprParseError> for CapProfileError {
    fn from(error: CapExprParseError) -> Self {
        Self::Document(error)
    }
}

/// A capability expression whose leaves are checked names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypedCapExpr {
    /// One capability, with its narrowing parameters as written.
    Atom {
        /// Checked capability name.
        cap: CapName,
        /// Scoped parameter bounds requested for `cap`.
        params: BTreeMap<String, ParamVal>,
    },
    /// Every child must hold.
    AllOf(Vec<Self>),
    /// One child must hold.
    AnyOf(Vec<Self>),
    /// The first child that holds is chosen.
    Prefer(Vec<Self>),
}

impl TypedCapExpr {
    fn from_expr(expr: &CapExpr) -> Result<Self, CapProfileError> {
        Ok(match expr {
            CapExpr::Atom { cap, params } => Self::Atom {
                cap: CapName::parse(cap)?,
                params: params.clone(),
            },
            CapExpr::AllOf(items) => Self::AllOf(Self::from_list(items)?),
            CapExpr::AnyOf(items) => Self::AnyOf(Self::from_list(items)?),
            CapExpr::Prefer(items) => Self::Prefer(Self::from_list(items)?),
        })
    }

    fn from_list(items: &[CapExpr]) -> Result<Vec<Self>, CapProfileError> {
        items.iter().map(Self::from_expr).collect()
    }

    /// The untyped expression with the same shape and names.
    #[must_use]
    pub fn to_expr(&self) -> CapExpr {
        match self {
            Self::Atom { cap, params } => CapExpr::atom_with_params(cap.as_str(), params.clone()),
            Self::AllOf(items) => CapExpr::AllOf(items.iter().map(Self::to_expr).collect()),
            Self::AnyOf(items) => CapExpr::AnyOf(items.iter().map(Self::to_expr).collect()),
            Self::Prefer(items) => CapExpr::Prefer(items.iter().map(Self::to_expr).collect()),
        }
    }

    /// Every capability named in this expression.
    #[must_use]
    pub fn names(&self) -> BTreeSet<CapName> {
        let mut out = BTreeSet::new();
        self.collect_names(&mut out);
        out
    }

    /// Whether this expression names no capabilities.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Atom { .. } => false,
            Self::AllOf(items) | Self::AnyOf(items) | Self::Prefer(items) => {
                items.iter().all(Self::is_empty)
            }
        }
    }

    fn collect_names(&self, out: &mut BTreeSet<CapName>) {
        match self {
            Self::Atom { cap, .. } => {
                out.insert(*cap);
            }
            Self::AllOf(items) | Self::AnyOf(items) | Self::Prefer(items) => {
                for item in items {
                    item.collect_names(out);
                }
            }
        }
    }
}

/// An optional clause whose expression has checked names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedOptionalClause {
    /// Identifier, unique within the profile.
    pub id: String,
    /// Checked expression.
    pub expr: TypedCapExpr,
    /// Note shown when the clause is not granted.
    pub degrade_note: Option<String>,
}

/// A capability-requirements document whose every name is checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedCapProfile {
    /// Schema version, as validated.
    pub schema_version: u32,
    /// Required expression.
    pub required: TypedCapExpr,
    /// Optional clauses, in document order.
    pub optional: Vec<TypedOptionalClause>,
}

impl TypedCapProfile {
    /// Validate `doc` and check every capability name against the registry.
    ///
    /// The first unknown name, in document order, is reported as written.
    pub fn from_doc(doc: &CapRequirementsDoc) -> Result<Self, CapProfileError> {
        validate_requirements_doc(doc)?;
        let required = TypedCapExpr::from_expr(&doc.required)?;
        let optional = doc
            .optional
            .iter()
            .map(|clause| {
                Ok(TypedOptionalClause {
                    id: clause.id.clone(),
                    expr: TypedCapExpr::from_expr(&clause.expr)?,
                    degrade_note: clause.degrade_note.clone(),
                })
            })
            .collect::<Result<Vec<_>, CapProfileError>>()?;
        Ok(Self {
            schema_version: doc.schema_version,
            required,
            optional,
        })
    }

    /// Parse a requirements TOML document straight into a typed profile.
    pub fn parse_toml(input: &str) -> Result<Self, CapProfileError> {
        Self::from_doc(&parse_requirements_toml(input)?)
    }

    /// The untyped document, equal to the one this profile was made from.
    #[must_use]
    pub fn to_doc(&self) -> CapRequirementsDoc {
        CapRequirementsDoc {
            schema_version: self.schema_version,
            required: self.required.to_expr(),
            optional: self
                .optional
                .iter()
                .map(|clause| OptionalClause {
                    id: clause.id.clone(),
                    expr: clause.expr.to_expr(),
                    degrade_note: clause.degrade_note.clone(),
                })
                .collect(),
        }
    }

    /// Every capability named anywhere in the profile, required or optional.
    #[must_use]
    pub fn names(&self) -> BTreeSet<CapName> {
        let mut out = BTreeSet::new();
        self.required.collect_names(&mut out);
        for clause in &self.optional {
            clause.expr.collect_names(&mut out);
        }
        out
    }

    /// Every capability named in the required expression.
    #[must_use]
    pub fn required_names(&self) -> BTreeSet<CapName> {
        self.required.names()
    }

    /// Every capability named across all optional clauses.
    #[must_use]
    pub fn optional_names(&self) -> BTreeSet<CapName> {
        let mut out = BTreeSet::new();
        for clause in &self.optional {
            clause.expr.collect_names(&mut out);
        }
        out
    }

    /// Whether `cap` appears anywhere in the profile (required or optional).
    #[must_use]
    pub fn contains(&self, cap: CapName) -> bool {
        self.names().contains(&cap)
    }

    /// Whether the profile declares at least one optional clause.
    #[must_use]
    pub fn has_optional(&self) -> bool {
        !self.optional.is_empty()
    }

    /// Look up an optional clause by its unique identifier.
    #[must_use]
    pub fn optional_clause(&self, id: &str) -> Option<&TypedOptionalClause> {
        self.optional.iter().find(|clause| clause.id == id)
    }

    /// Capability names this profile names (required or optional) that
    /// `other` does not — the typed form of a profile diff, for review
    /// surfaces that must show what an update newly asks for (#26114).
    /// Names compare as [`CapName`], never as raw strings.
    #[must_use]
    pub fn names_not_in(&self, other: &Self) -> BTreeSet<CapName> {
        self.names().difference(&other.names()).copied().collect()
    }

    /// True when every capability this profile names is also named by
    /// `other`: an update that stays within an already-granted profile
    /// needs no new consent for capability names.
    #[must_use]
    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.names().is_subset(&other.names())
    }

    /// Required names of this profile that `other` does not name at
    /// all — the subset of [`Self::names_not_in`] that would refuse,
    /// rather than merely degrade, if ungranted.
    #[must_use]
    pub fn required_names_not_in(&self, other: &Self) -> BTreeSet<CapName> {
        self.required_names()
            .difference(&other.names())
            .copied()
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
        CapRequirementsDoc {
            schema_version: 1,
            required,
            optional,
        }
    }

    #[test]
    fn a_misspelled_name_is_refused_with_the_name_as_written() {
        let input = r#"
            schema_version = 1
            required = { op = "all_of", items = [{ cap = "time.now" }, { cap = "time.nwo" }] }
        "#;
        let error = TypedCapProfile::parse_toml(input).unwrap_err();
        assert_eq!(
            error,
            CapProfileError::UnknownCapability {
                name: "time.nwo".into()
            }
        );
        assert!(error.to_string().contains("`time.nwo`"));
    }

    #[test]
    fn wildcard_marker_and_probe_are_refused() {
        for name in ["*", "<unknown>", "fake.cap"] {
            assert_eq!(
                CapName::parse(name),
                Err(CapProfileError::UnknownCapability { name: name.into() })
            );
        }
        assert_eq!(
            CapName::parse(TEST_PROBE),
            Err(CapProfileError::TestOnlyCapability)
        );
    }

    #[test]
    fn a_misspelled_optional_name_is_refused_too() {
        let input = doc(
            CapExpr::atom("time.now"),
            vec![OptionalClause {
                id: "fetch".into(),
                expr: CapExpr::AnyOf(vec![
                    CapExpr::atom("http.fetch"),
                    CapExpr::atom("http.fecth"),
                ]),
                degrade_note: None,
            }],
        );
        assert_eq!(
            TypedCapProfile::from_doc(&input),
            Err(CapProfileError::UnknownCapability {
                name: "http.fecth".into()
            })
        );
    }

    #[test]
    fn structural_errors_keep_their_document_error() {
        let mut input = doc(CapExpr::atom("time.now"), vec![]);
        input.schema_version = 999;
        assert_eq!(
            TypedCapProfile::from_doc(&input),
            Err(CapProfileError::Document(
                CapExprParseError::UnsupportedSchemaVersion(999)
            ))
        );
    }

    #[test]
    fn every_registry_provider_round_trips_unchanged() {
        for manifest in PROVIDER_REGISTRY.entries() {
            if manifest.name == TEST_PROBE {
                continue;
            }
            let input = doc(
                CapExpr::Prefer(vec![
                    CapExpr::atom(manifest.name),
                    CapExpr::AllOf(vec![CapExpr::atom(manifest.name)]),
                ]),
                vec![OptionalClause {
                    id: "again".into(),
                    expr: CapExpr::AnyOf(vec![CapExpr::atom(manifest.name)]),
                    degrade_note: Some("works without it".into()),
                }],
            );
            let profile = TypedCapProfile::from_doc(&input).unwrap();
            assert_eq!(profile.to_doc(), input, "{}", manifest.name);
            let names: Vec<&str> = profile.names().iter().map(|name| name.as_str()).collect();
            assert_eq!(names, vec![manifest.name]);
            assert_eq!(
                CapName::parse(manifest.name).unwrap().manifest().name,
                manifest.name
            );
        }
    }

    #[test]
    fn toml_documents_round_trip_with_parameters() {
        let input = r#"
            [capabilities.requirements]
            schema_version = 1
            required = { op = "all_of", items = [
                { cap = "time.now" },
                { cap = "http.fetch", params = { allow = ["example.com"] } },
            ] }

            [[capabilities.requirements.optional]]
            id = "history"
            degrade_note = "no scrollback"
            expr = { cap = "chat.history" }
        "#;
        let parsed = parse_requirements_toml(input).unwrap();
        let profile = TypedCapProfile::parse_toml(input).unwrap();
        assert_eq!(profile.to_doc(), parsed);
        let names: Vec<String> = profile.names().iter().map(ToString::to_string).collect();
        assert_eq!(names, vec!["chat.history", "http.fetch", "time.now"]);
    }

    #[test]
    fn typed_expr_and_profile_query_helpers_reflect_structure() {
        let empty = TypedCapExpr::AllOf(vec![]);
        assert!(empty.is_empty());
        assert!(empty.names().is_empty());

        let time_now = CapName::parse("time.now").unwrap();
        let chat_history = CapName::parse("chat.history").unwrap();
        let random_u64 = CapName::parse("random.u64").unwrap();

        let input = doc(
            CapExpr::atom("time.now"),
            vec![OptionalClause {
                id: "history".into(),
                expr: CapExpr::atom("chat.history"),
                degrade_note: Some("no scrollback".into()),
            }],
        );
        let profile = TypedCapProfile::from_doc(&input).unwrap();
        assert!(!profile.required.is_empty());
        assert!(profile.required_names().contains(&time_now));
        assert!(!profile.required_names().contains(&chat_history));
        assert!(profile.optional_names().contains(&chat_history));
        assert!(profile.contains(time_now));
        assert!(profile.contains(chat_history));
        assert!(!profile.contains(random_u64));
        assert!(profile.has_optional());
        assert_eq!(
            profile
                .optional_clause("history")
                .unwrap()
                .degrade_note
                .as_deref(),
            Some("no scrollback")
        );
        assert!(profile.optional_clause("missing").is_none());
    }
    #[test]
    fn profile_diff_helpers_compare_typed_names() {
        let base = TypedCapProfile::from_doc(&doc(
            CapExpr::atom("time.now"),
            vec![OptionalClause {
                id: "history".into(),
                expr: CapExpr::atom("chat.history"),
                degrade_note: None,
            }],
        ))
        .unwrap();
        let widened = TypedCapProfile::from_doc(&doc(
            CapExpr::AllOf(vec![
                CapExpr::atom("time.now"),
                CapExpr::atom("http.fetch"),
            ]),
            vec![OptionalClause {
                id: "history".into(),
                expr: CapExpr::atom("chat.history"),
                degrade_note: None,
            }],
        ))
        .unwrap();
        let names = |set: BTreeSet<CapName>| {
            set.iter().map(|name| name.as_str()).collect::<Vec<_>>()
        };
        assert!(base.is_subset_of(&widened));
        assert!(!widened.is_subset_of(&base));
        assert_eq!(names(widened.names_not_in(&base)), vec!["http.fetch"]);
        assert_eq!(
            names(widened.required_names_not_in(&base)),
            vec!["http.fetch"]
        );
        assert!(base.names_not_in(&widened).is_empty());
        assert!(base.required_names_not_in(&widened).is_empty());
        assert!(base.is_subset_of(&base));
    }
}
