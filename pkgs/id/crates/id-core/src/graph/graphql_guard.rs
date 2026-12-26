//! Pre-execution static guard for GraphQL documents (#21451,
//! IDEA-0467 / IDEA-0593, first code slice).
//!
//! The id-graphql server adapter and the pure-Roc client are future
//! work. What every surface needs before either exists is the static
//! check this module performs on a parsed document, before any resolver
//! runs:
//!
//! - **AST denial-of-service caps.** Depth, total field count and complexity are
//!   bounded by operator [`GraphqlCaps`] a request cannot raise. A
//!   field marked as a list multiplies the cost of its subtree by
//!   [`LIST_FACTOR`], so a shallow document cannot hide an expensive
//!   one inside a single list field. Fragment spreads are expanded
//!   before counting, and a fragment cycle is refused rather than
//!   expanded forever.
//! - **Introspection refusal.** `__schema`, `__type` and friends are
//!   refused unless the operator caps explicitly allow introspection.
//! - **Capability-filtered fields.** A [`FieldPolicy`] decides, per
//!   field path, whether the querier may read that field at all. Under
//!   [`DisclosureProfile::DiscloseUnauthorized`] a denied field refuses
//!   the document; under [`DisclosureProfile::LowDisclosure`] the field
//!   and its subtree are pruned and named in the report, so a denied
//!   field changes neither the executed shape nor the cost a caller can
//!   observe beyond the pruned names the caller itself supplied.
//!
//! The guard is pure: it takes the document tree an adapter parsed and
//! returns a [`GuardReport`] (the measured depth, field count and
//! complexity, plus any pruned paths) or a [`GuardError`]. It executes
//! nothing.

use std::collections::BTreeMap;
use std::fmt;

use super::query::DisclosureProfile;

/// Cost multiplier applied to the subtree of a list field.
pub const LIST_FACTOR: u32 = 10;

/// One field of a parsed GraphQL document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GqlField {
    /// The field name (`__schema` and friends are introspection).
    pub name: String,
    /// True when the field returns a list; its subtree costs
    /// [`LIST_FACTOR`] times as much.
    pub list: bool,
    /// Selection set below this field.
    pub children: Vec<Self>,
    /// Names of fragments spread at this point of the selection set.
    pub spreads: Vec<String>,
}

/// A named fragment definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GqlFragment {
    /// The fragment name spreads refer to.
    pub name: String,
    /// Its selection set.
    pub fields: Vec<GqlField>,
}

/// Which operation a document carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// A read.
    Query,
    /// A write; the guard is read-oriented, mutations are refused
    /// unless a future adapter opts in elsewhere.
    Mutation,
    /// A subscription over the held session.
    Subscription,
}

/// One parsed GraphQL document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GqlDocument {
    /// The operation kind.
    pub kind: OperationKind,
    /// The operation's selection set.
    pub fields: Vec<GqlField>,
    /// Fragment definitions, by name.
    pub fragments: Vec<GqlFragment>,
}

/// Operator-validated ceilings. Requests cannot raise them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphqlCaps {
    /// Deepest selection nesting, after fragment expansion.
    pub max_depth: u32,
    /// Most fields one document may select, after expansion.
    pub max_fields: u32,
    /// Most complexity units one document may cost.
    pub max_complexity: u32,
    /// Whether introspection fields are allowed at all.
    pub allow_introspection: bool,
}

impl GraphqlCaps {
    /// The initial deployment ceilings.
    pub const INITIAL: Self = Self {
        max_depth: 10,
        max_fields: 200,
        max_complexity: 1_000,
        allow_introspection: false,
    };
}

/// Decides which field paths the querier may read.
pub trait FieldPolicy {
    /// Whether the field at `path` (field names from the operation
    /// root) may be read.
    fn may_read_field(&self, path: &[&str]) -> bool;

    /// How the guard handles a denied field.
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

/// The measurements of an accepted document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardReport {
    /// Deepest selection nesting, after fragment expansion.
    pub depth: u32,
    /// Fields selected, after expansion and pruning.
    pub fields: u32,
    /// Complexity units, after pruning.
    pub complexity: u32,
    /// Paths pruned under low disclosure, in visit order.
    pub pruned: Vec<String>,
}

/// Why a document was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardError {
    /// The document exceeds a depth, field or complexity ceiling, or
    /// is otherwise malformed for the guard.
    LimitExceeded(&'static str),
    /// A fragment spread is cyclic or names no fragment.
    BadFragment(String),
    /// An introspection field was selected while introspection is off.
    IntrospectionRefused(String),
    /// A field the policy denies, under the disclosing profile.
    DeniedField(String),
    /// Mutations do not pass the read guard.
    NotARead,
}

impl GuardError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::LimitExceeded(_) => "limit_exceeded",
            Self::BadFragment(_) => "bad_fragment",
            Self::IntrospectionRefused(_) => "introspection_refused",
            Self::DeniedField(_) => "denied_field",
            Self::NotARead => "not_a_read",
        }
    }
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LimitExceeded(why) => write!(f, "graphql document refused: {why}"),
            Self::BadFragment(name) => write!(f, "graphql fragment problem at {name}"),
            Self::IntrospectionRefused(path) => {
                write!(f, "graphql introspection refused at {path}")
            }
            Self::DeniedField(path) => {
                write!(f, "graphql field the caller may not read: {path}")
            }
            Self::NotARead => write!(f, "graphql mutations do not pass the read guard"),
        }
    }
}

impl std::error::Error for GuardError {}

struct Guard<'a> {
    caps: &'a GraphqlCaps,
    policy: &'a dyn FieldPolicy,
    fragments: BTreeMap<&'a str, &'a GqlFragment>,
    depth: u32,
    fields: u32,
    complexity: u32,
    pruned: Vec<String>,
}

impl Guard<'_> {
    /// Walks one selection set. Returns the subtree complexity under
    /// the multiplier inherited from enclosing list fields.
    fn walk(
        &mut self,
        fields: &[GqlField],
        depth: u32,
        multiplier: u32,
        path: &mut Vec<String>,
        spread_stack: &mut Vec<String>,
    ) -> Result<u32, GuardError> {
        let mut total = 0_u32;
        for field in fields {
            let mut local_path = path.clone();
            local_path.push(field.name.clone());
            let joined = local_path.join(".");
            if field.name.starts_with("__") && !self.caps.allow_introspection {
                return Err(GuardError::IntrospectionRefused(joined));
            }
            let path_refs: Vec<&str> = local_path.iter().map(String::as_str).collect();
            if !self.policy.may_read_field(&path_refs) {
                match self.policy.disclosure_profile() {
                    DisclosureProfile::DiscloseUnauthorized => {
                        return Err(GuardError::DeniedField(joined));
                    }
                    DisclosureProfile::LowDisclosure => {
                        self.pruned.push(joined);
                        continue;
                    }
                }
            }
            self.depth = self.depth.max(depth);
            if depth > self.caps.max_depth {
                return Err(GuardError::LimitExceeded("depth over the ceiling"));
            }
            self.fields += 1;
            if self.fields > self.caps.max_fields {
                return Err(GuardError::LimitExceeded("field count over the ceiling"));
            }
            let own = multiplier;
            let child_multiplier = if field.list {
                multiplier.saturating_mul(LIST_FACTOR)
            } else {
                multiplier
            };
            let mut cost = own;
            cost += self.walk(
                &field.children,
                depth + 1,
                child_multiplier,
                &mut local_path,
                spread_stack,
            )?;
            for spread in &field.spreads {
                if spread_stack.iter().any(|s| s == spread) {
                    return Err(GuardError::BadFragment(spread.clone()));
                }
                let Some(fragment) = self.fragments.get(spread.as_str()) else {
                    return Err(GuardError::BadFragment(spread.clone()));
                };
                spread_stack.push(spread.clone());
                cost += self.walk(
                    &fragment.fields,
                    depth + 1,
                    child_multiplier,
                    &mut local_path,
                    spread_stack,
                )?;
                spread_stack.pop();
            }
            total = total.saturating_add(cost);
            if total > self.caps.max_complexity {
                return Err(GuardError::LimitExceeded("complexity over the ceiling"));
            }
        }
        Ok(total)
    }
}

/// Runs the static guard over `document`.
///
/// # Errors
///
/// [`GuardError`] for a mutation, a fragment problem, an introspection
/// field while introspection is off, a denied field under the
/// disclosing profile, or a blown ceiling.
pub fn guard(
    document: &GqlDocument,
    policy: &dyn FieldPolicy,
    caps: &GraphqlCaps,
) -> Result<GuardReport, GuardError> {
    if document.kind == OperationKind::Mutation {
        return Err(GuardError::NotARead);
    }
    if caps.max_depth == 0 || caps.max_fields == 0 || caps.max_complexity == 0 {
        return Err(GuardError::LimitExceeded("caps must all be at least 1"));
    }
    let mut state = Guard {
        caps,
        policy,
        fragments: document
            .fragments
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect(),
        depth: 0,
        fields: 0,
        complexity: 0,
        pruned: Vec::new(),
    };
    let complexity = state.walk(&document.fields, 1, 1, &mut Vec::new(), &mut Vec::new())?;
    state.complexity = complexity;
    if state.complexity > caps.max_complexity {
        return Err(GuardError::LimitExceeded("complexity over the ceiling"));
    }
    Ok(GuardReport {
        depth: state.depth,
        fields: state.fields,
        complexity: state.complexity,
        pruned: state.pruned,
    })
}
