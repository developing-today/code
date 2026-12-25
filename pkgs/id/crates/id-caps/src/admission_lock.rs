//! Declarative admission locks (#21488, IDEA-0548), slice 1: the pure core.
//!
//! A lock is a bounded, side-effect-free boolean expression attached to one
//! domain (world, parcel or room) for one admission [`Verb`]. It only
//! narrows: the host checks the verb's [`WorldScopes`] bit first and then
//! the lock, so a lock can refuse what a capability allows but can never
//! allow what it does not. Design record:
//! `doc/2026-12-09_design_id21488_admission_locks_powers.md`.
//!
//! ## Negation
//!
//! [`crate::cap_expr::CapExpr`] has no negation because a requester could
//! gain by offering less. The same trap exists here for exactly one atom,
//! [`LockExpr::Scope`], which is a fact the subject presents. Every other
//! atom is a fact the world holds. So [`LockExpr::Not`] may wrap only
//! subtrees built from world-held atoms; [`validate_lock`] refuses a `not`
//! over `scope` or over an indirect `lock` (whose target may change later).
//!
//! ## Fail-closed rules
//!
//! - Bounds ([`MAX_LOCK_DEPTH`], [`MAX_LOCK_NODES`], [`MAX_NAME_BYTES`]) are
//!   checked when a lock is saved, so an over-sized lock is never in force.
//! - An unknown role, tag or writer set evaluates to false. An indirect
//!   lock whose target is missing, or whose chain runs past
//!   [`MAX_INDIRECT_HOPS`], evaluates to false.
//! - Unknown node kinds, unknown fields, bad key hex and unknown scope names
//!   are refused at parse or validation time.
//!
//! World wiring (journaled `lock.*` events, petname resolution at save,
//! composition across domains in `authorize`) is slice 3 and lives in
//! `id-worlds`; nothing here reads a journal or a clock.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::world_scopes::WorldScopes;

/// Maximum nesting depth of one lock.
pub const MAX_LOCK_DEPTH: usize = 12;

/// Maximum number of nodes in one lock.
pub const MAX_LOCK_NODES: usize = 128;

/// Maximum indirect `lock` hops along any evaluation path, across domains.
pub const MAX_INDIRECT_HOPS: usize = 4;

/// Maximum byte length of a role, tag or domain name.
pub const MAX_NAME_BYTES: usize = 64;

/// Maximum byte length of an authoring document accepted by
/// [`parse_lock_doc`]. Bounds parser work before any validation runs.
pub const MAX_LOCK_DOC_BYTES: usize = 16 * 1024;

/// An admission verb. Each verb narrows one existing scope (design §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verb {
    /// Join the world, enter a parcel or room. Narrows `JOIN`.
    Enter,
    /// Submit input to objects in the domain. Narrows `INPUT`.
    Use,
    /// Send chat lines in the domain. Narrows `CHAT`.
    Speak,
    /// Install or upgrade program and objects. Narrows `BUILDER`.
    Build,
    /// Mint narrower capabilities naming the domain. Narrows `DELEGATE`.
    Delegate,
}

impl Verb {
    /// Every verb, in a stable order.
    pub const ALL: [Self; 5] = [
        Self::Enter,
        Self::Use,
        Self::Speak,
        Self::Build,
        Self::Delegate,
    ];

    /// The scope this verb narrows. The scope check runs before the lock.
    #[must_use]
    pub const fn scope(self) -> WorldScopes {
        match self {
            Self::Enter => WorldScopes::JOIN,
            Self::Use => WorldScopes::INPUT,
            Self::Speak => WorldScopes::CHAT,
            Self::Build => WorldScopes::BUILDER,
            Self::Delegate => WorldScopes::DELEGATE,
        }
    }

    /// The verb's stable name, as written in lock documents.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Enter => "enter",
            Self::Use => "use",
            Self::Speak => "speak",
            Self::Build => "build",
            Self::Delegate => "delegate",
        }
    }

    /// Parse a verb name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

impl fmt::Display for Verb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A reference to another domain's lock for one verb (indirect delegation,
/// like the `@obj` lock key of MUSH servers).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockRef {
    /// The referenced domain, in the same world (for example `world`,
    /// `parcel:stage`, `room:lobby`). Opaque to this module.
    pub domain: String,
    /// The referenced verb.
    pub verb: Verb,
}

/// A lock expression.
///
/// Serialized as single-key tables, which is also the
/// authoring form: `{ role = "moderator" }`, `{ all-of = [ ... ] }`,
/// `{ not = { tag = "muted" } }`, `{ lock = { domain = "room:stage", verb = "speak" } }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LockExpr {
    /// Every child passes. `all-of = []` passes.
    AllOf(Vec<Self>),
    /// At least one child passes. `any-of = []` fails.
    AnyOf(Vec<Self>),
    /// The child fails. Only over world-held atoms (module docs).
    Not(Box<Self>),
    /// The acting agent is this key (64 hex characters).
    Key(String),
    /// The acting agent holds this role in the world.
    Role(String),
    /// The world has put this tag on the acting agent.
    Tag(String),
    /// The acting agent is admitted by this writer set's current version
    /// (set id, 64 hex characters).
    Member(String),
    /// The presented capability carries this scope (a [`WorldScopes`]
    /// name: `join`, `chat`, `input`, `delegate`, `history`, `builder`,
    /// `moderator`). Subject-presented, so never under `not`.
    Scope(String),
    /// The agent passes another domain's lock for a verb.
    Lock(LockRef),
    /// A constant.
    Const(bool),
}

impl LockExpr {
    /// Nesting depth; an atom has depth 1.
    #[must_use]
    pub fn depth(&self) -> usize {
        match self {
            Self::AllOf(kids) | Self::AnyOf(kids) => {
                1 + kids.iter().map(Self::depth).max().unwrap_or(0)
            }
            Self::Not(kid) => 1 + kid.depth(),
            _ => 1,
        }
    }

    /// Total node count.
    #[must_use]
    pub fn node_count(&self) -> usize {
        match self {
            Self::AllOf(kids) | Self::AnyOf(kids) => {
                1 + kids.iter().map(Self::node_count).sum::<usize>()
            }
            Self::Not(kid) => 1 + kid.node_count(),
            _ => 1,
        }
    }

    /// Whether this subtree contains a subject-presented or indirect atom,
    /// which `not` may not wrap.
    fn has_unnegatable_atom(&self) -> bool {
        match self {
            Self::AllOf(kids) | Self::AnyOf(kids) => kids.iter().any(Self::has_unnegatable_atom),
            Self::Not(kid) => kid.has_unnegatable_atom(),
            Self::Scope(_) | Self::Lock(_) => true,
            _ => false,
        }
    }

    /// Every indirect reference in this lock, in a stable order.
    #[must_use]
    pub fn references(&self) -> BTreeSet<LockRef> {
        let mut out = BTreeSet::new();
        self.collect_refs(&mut out);
        out
    }

    fn collect_refs(&self, out: &mut BTreeSet<LockRef>) {
        match self {
            Self::AllOf(kids) | Self::AnyOf(kids) => kids.iter().for_each(|k| k.collect_refs(out)),
            Self::Not(kid) => kid.collect_refs(out),
            Self::Lock(r) => {
                out.insert(r.clone());
            }
            _ => {}
        }
    }
}

/// Why a lock was refused at save time. Each variant has a stable
/// [`LockError::code`] for journaled refusals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockError {
    /// The authoring document is not valid TOML or not a lock document.
    Parse(String),
    /// The authoring document is larger than [`MAX_LOCK_DOC_BYTES`].
    TooLarge,
    /// A `[lock.<verb>]` table names no known verb.
    UnknownVerb(String),
    /// Deeper than [`MAX_LOCK_DEPTH`].
    TooDeep,
    /// More nodes than [`MAX_LOCK_NODES`].
    TooManyNodes,
    /// A role, tag or domain name is empty, longer than [`MAX_NAME_BYTES`],
    /// has leading/trailing whitespace, or contains a control character.
    BadName,
    /// A key or set id is not 64 hex characters.
    BadKey(String),
    /// A scope atom names no [`WorldScopes`] scope.
    UnknownScope(String),
    /// `not` wraps a `scope` or `lock` atom.
    NegatedPresentedFact,
    /// Indirect references form a cycle through this reference.
    Cycle(LockRef),
    /// An indirect chain is longer than [`MAX_INDIRECT_HOPS`].
    TooManyHops,
}

impl LockError {
    /// Stable refusal code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Parse(_) => "lock.parse",
            Self::TooLarge => "lock.too_large",
            Self::UnknownVerb(_) => "lock.unknown_verb",
            Self::TooDeep => "lock.too_deep",
            Self::TooManyNodes => "lock.too_many_nodes",
            Self::BadName => "lock.bad_name",
            Self::BadKey(_) => "lock.bad_key",
            Self::UnknownScope(_) => "lock.unknown_scope",
            Self::NegatedPresentedFact => "lock.negated_presented_fact",
            Self::Cycle(_) => "lock.cycle",
            Self::TooManyHops => "lock.too_many_hops",
        }
    }
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(msg) => write!(f, "not a lock document: {msg}"),
            Self::TooLarge => write!(f, "lock document is larger than {MAX_LOCK_DOC_BYTES} bytes"),
            Self::UnknownVerb(v) => write!(f, "unknown verb {v:?}"),
            Self::TooDeep => write!(f, "lock is deeper than {MAX_LOCK_DEPTH}"),
            Self::TooManyNodes => write!(f, "lock has more than {MAX_LOCK_NODES} nodes"),
            Self::BadName => write!(
                f,
                "a name is empty, longer than {MAX_NAME_BYTES} bytes, has leading or trailing whitespace, or contains a control character"
            ),
            Self::BadKey(k) => write!(f, "{k:?} is not 64 hex characters"),
            Self::UnknownScope(s) => write!(f, "unknown scope {s:?}"),
            Self::NegatedPresentedFact => {
                write!(
                    f,
                    "`not` may not wrap `scope` or `lock`: the subject could pass it by presenting less"
                )
            }
            Self::Cycle(r) => write!(
                f,
                "indirect lock {}/{} is part of a cycle",
                r.domain, r.verb
            ),
            Self::TooManyHops => {
                write!(f, "indirect lock chain is longer than {MAX_INDIRECT_HOPS}")
            }
        }
    }
}

impl std::error::Error for LockError {}

/// Parse a scope name used by [`LockExpr::Scope`].
#[must_use]
pub fn scope_by_name(name: &str) -> Option<WorldScopes> {
    match name {
        "join" => Some(WorldScopes::JOIN),
        "chat" => Some(WorldScopes::CHAT),
        "input" => Some(WorldScopes::INPUT),
        "delegate" => Some(WorldScopes::DELEGATE),
        "history" => Some(WorldScopes::HISTORY),
        "builder" => Some(WorldScopes::BUILDER),
        "moderator" => Some(WorldScopes::MODERATOR),
        _ => None,
    }
}

/// Decode 64 hex characters into 32 bytes.
#[must_use]
pub fn decode_key_hex(s: &str) -> Option<[u8; 32]> {
    let bytes = s.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_val(pair[0])?;
        let lo = hex_val(pair[1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

const fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

const fn check_stored_name(name: &str) -> Result<(), LockError> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err(LockError::BadName);
    }
    Ok(())
}

fn check_name(name: &str) -> Result<(), LockError> {
    check_stored_name(name)?;
    if name.trim() != name || name.chars().any(char::is_control) {
        return Err(LockError::BadName);
    }
    Ok(())
}

/// Validate one lock on its own: bounds, names, keys, scopes, and `not`
/// placement. Indirect references are checked by [`validate_references`],
/// which needs the other domains' locks.
///
/// # Errors
///
/// The first [`LockError`] found.
pub fn validate_lock(lock: &LockExpr) -> Result<(), LockError> {
    validate_with(lock, check_name)
}

/// Validate a lock that was already saved, such as one read from a journal.
///
/// This is [`validate_lock`] except that names are checked for length only.
/// Locks saved before the whitespace and control character rule must still
/// load, or the world holding them could not open.
///
/// # Errors
///
/// The first [`LockError`] found.
pub fn validate_stored_lock(lock: &LockExpr) -> Result<(), LockError> {
    validate_with(lock, check_stored_name)
}

type NameCheck = fn(&str) -> Result<(), LockError>;

fn validate_with(lock: &LockExpr, check: NameCheck) -> Result<(), LockError> {
    if lock.depth() > MAX_LOCK_DEPTH {
        return Err(LockError::TooDeep);
    }
    if lock.node_count() > MAX_LOCK_NODES {
        return Err(LockError::TooManyNodes);
    }
    validate_node(lock, check)
}

fn validate_node(node: &LockExpr, check: NameCheck) -> Result<(), LockError> {
    match node {
        LockExpr::AllOf(kids) | LockExpr::AnyOf(kids) => {
            kids.iter().try_for_each(|kid| validate_node(kid, check))
        }
        LockExpr::Not(kid) => {
            if kid.has_unnegatable_atom() {
                return Err(LockError::NegatedPresentedFact);
            }
            validate_node(kid, check)
        }
        // Intentionally case-insensitive (`0-9a-fA-F`) for backward
        // compatibility: evaluation compares the decoded `[u8; 32]` bytes.
        LockExpr::Key(k) | LockExpr::Member(k) => decode_key_hex(k)
            .map(|_| ())
            .ok_or_else(|| LockError::BadKey(k.clone())),
        LockExpr::Role(n) | LockExpr::Tag(n) => check(n),
        LockExpr::Scope(s) => scope_by_name(s)
            .map(|_| ())
            .ok_or_else(|| LockError::UnknownScope(s.clone())),
        LockExpr::Lock(r) => check(&r.domain),
        LockExpr::Const(_) => Ok(()),
    }
}

/// Supplies other domains' locks for indirect references.
pub trait LockResolver {
    /// The lock stored for `domain` and `verb`, if any.
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr>;
}

impl LockResolver for BTreeMap<LockRef, LockExpr> {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.get(&LockRef {
            domain: domain.to_owned(),
            verb,
        })
    }
}

/// A resolver with no other locks: every indirect reference is missing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLocks;

impl LockResolver for NoLocks {
    fn lock(&self, _domain: &str, _verb: Verb) -> Option<&LockExpr> {
        None
    }
}

/// Check that saving `lock` as `at` keeps indirect references acyclic.
///
/// The check also refuses a chain longer than [`MAX_INDIRECT_HOPS`],
/// reading the other domains' current locks from `resolver`. A reference
/// to a missing lock is allowed
/// (it evaluates to false until that lock exists).
///
/// # Errors
///
/// [`LockError::Cycle`] naming a reference on the cycle, or
/// [`LockError::TooManyHops`].
pub fn validate_references(
    at: &LockRef,
    lock: &LockExpr,
    resolver: &dyn LockResolver,
) -> Result<(), LockError> {
    let mut path = vec![at.clone()];
    walk_refs(lock, resolver, at, &mut path)
}

fn walk_refs(
    lock: &LockExpr,
    resolver: &dyn LockResolver,
    saving: &LockRef,
    path: &mut Vec<LockRef>,
) -> Result<(), LockError> {
    for r in lock.references() {
        if path.contains(&r) {
            return Err(LockError::Cycle(r));
        }
        // `path` holds the saved lock plus one entry per hop taken so far.
        if path.len() > MAX_INDIRECT_HOPS {
            return Err(LockError::TooManyHops);
        }
        // The lock being saved replaces whatever the resolver holds for it.
        let next = if &r == saving {
            None
        } else {
            resolver.lock(&r.domain, r.verb)
        };
        if let Some(next) = next {
            path.push(r);
            walk_refs(next, resolver, saving, path)?;
            path.pop();
        }
    }
    Ok(())
}

/// The facts a lock is evaluated against, built once per check by the host
/// (design §3.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdmissionFacts {
    /// The acting agent's key.
    pub agent: [u8; 32],
    /// Other keys the acting agent's account holds. A `key` atom passes
    /// for the agent's own key or any of these.
    pub keys: BTreeSet<[u8; 32]>,
    /// Roles the agent holds in this world.
    pub roles: BTreeSet<String>,
    /// Tags the world has put on the agent.
    pub tags: BTreeSet<String>,
    /// Writer sets (by id) whose current version admits the agent.
    pub members: BTreeSet<[u8; 32]>,
    /// Effective scopes of the presented capability chain.
    pub scopes: Option<WorldScopes>,
}

/// The result of evaluating a lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// Whether the lock passed.
    pub admitted: bool,
    /// The atom that decided the outcome, for refusal traces: for an
    /// `all-of` refusal, the first failing atom (short-circuit left to
    /// right); for an `any-of` refusal, the last failing alternative; and
    /// `None` when the deciding branch is an empty `all-of` or `any-of`
    /// (including `not(all-of([]))` and `not(any-of([]))`).
    pub deciding: Option<LockExpr>,
}

/// Evaluate `lock` against `facts`, following indirect references through
/// `resolver`. Pure and deterministic; short-circuits left to right.
#[must_use]
pub fn evaluate(lock: &LockExpr, facts: &AdmissionFacts, resolver: &dyn LockResolver) -> Decision {
    let (admitted, deciding) = eval_node(lock, facts, resolver, 0);
    Decision {
        admitted,
        deciding: deciding.cloned(),
    }
}

fn eval_node<'a>(
    node: &'a LockExpr,
    facts: &AdmissionFacts,
    resolver: &'a dyn LockResolver,
    hops: usize,
) -> (bool, Option<&'a LockExpr>) {
    match node {
        LockExpr::AllOf(kids) => {
            let mut last = None;
            for kid in kids {
                let (ok, why) = eval_node(kid, facts, resolver, hops);
                if !ok {
                    return (false, why);
                }
                last = why;
            }
            (true, last)
        }
        LockExpr::AnyOf(kids) => {
            let mut last = None;
            for kid in kids {
                let (ok, why) = eval_node(kid, facts, resolver, hops);
                if ok {
                    return (true, why);
                }
                last = why;
            }
            (false, last)
        }
        LockExpr::Not(kid) => {
            let (ok, why) = eval_node(kid, facts, resolver, hops);
            (!ok, why)
        }
        LockExpr::Key(k) => (
            decode_key_hex(k).is_some_and(|key| key == facts.agent || facts.keys.contains(&key)),
            Some(node),
        ),
        LockExpr::Role(r) => (facts.roles.contains(r), Some(node)),
        LockExpr::Tag(t) => (facts.tags.contains(t), Some(node)),
        LockExpr::Member(m) => (
            decode_key_hex(m).is_some_and(|id| facts.members.contains(&id)),
            Some(node),
        ),
        LockExpr::Scope(s) => {
            let ok = match (scope_by_name(s), facts.scopes) {
                (Some(want), Some(have)) => have.contains(want),
                _ => false,
            };
            (ok, Some(node))
        }
        LockExpr::Lock(r) => {
            if hops >= MAX_INDIRECT_HOPS {
                return (false, Some(node));
            }
            match resolver.lock(&r.domain, r.verb) {
                Some(target) => {
                    let (ok, why) = eval_node(target, facts, resolver, hops + 1);
                    (ok, why.or(Some(node)))
                }
                None => (false, Some(node)),
            }
        }
        LockExpr::Const(b) => (*b, Some(node)),
    }
}

/// The locks one domain holds, by verb.
pub type DomainLocks = BTreeMap<Verb, LockExpr>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLockDoc {
    lock: BTreeMap<String, LockExpr>,
}

/// Parse an authoring document of `[lock.<verb>]` tables.
///
/// Each lock is validated on its own ([`validate_lock`]). Indirect references are checked
/// separately, against the world's other locks, by [`validate_references`].
///
/// ```toml
/// [lock.speak]
/// any-of = [ { role = "moderator" }, { not = { tag = "muted" } } ]
/// ```
///
/// # Errors
///
/// [`LockError::TooLarge`], [`LockError::Parse`], [`LockError::UnknownVerb`],
/// or the first validation error.
pub fn parse_lock_doc(input: &str) -> Result<DomainLocks, LockError> {
    if input.len() > MAX_LOCK_DOC_BYTES {
        return Err(LockError::TooLarge);
    }
    let raw: RawLockDoc = toml::from_str(input).map_err(|e| LockError::Parse(e.to_string()))?;
    let mut out = DomainLocks::new();
    for (name, lock) in raw.lock {
        let verb = Verb::from_name(&name).ok_or(LockError::UnknownVerb(name))?;
        validate_lock(&lock)?;
        out.insert(verb, lock);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    const A: [u8; 32] = [0xaa; 32];
    const B: [u8; 32] = [0xbb; 32];

    fn hex(k: [u8; 32]) -> String {
        k.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    fn facts(agent: [u8; 32]) -> AdmissionFacts {
        AdmissionFacts {
            agent,
            scopes: Some(WorldScopes::GUEST),
            ..AdmissionFacts::default()
        }
    }

    fn role(r: &str) -> LockExpr {
        LockExpr::Role(r.into())
    }

    fn tag(t: &str) -> LockExpr {
        LockExpr::Tag(t.into())
    }

    fn lref(domain: &str, verb: Verb) -> LockRef {
        LockRef {
            domain: domain.into(),
            verb,
        }
    }

    #[test]
    fn verbs_narrow_their_scopes_and_round_trip_names() {
        assert_eq!(Verb::Enter.scope(), WorldScopes::JOIN);
        assert_eq!(Verb::Speak.scope(), WorldScopes::CHAT);
        assert_eq!(Verb::Use.scope(), WorldScopes::INPUT);
        assert_eq!(Verb::Build.scope(), WorldScopes::BUILDER);
        assert_eq!(Verb::Delegate.scope(), WorldScopes::DELEGATE);
        for v in Verb::ALL {
            assert_eq!(Verb::from_name(v.name()), Some(v));
        }
        assert_eq!(Verb::from_name("teleport"), None);
    }

    #[test]
    fn parses_the_authoring_form() {
        let doc = format!(
            r#"
[lock.speak]
any-of = [
  {{ role = "moderator" }},
  {{ all-of = [ {{ member = "{}" }}, {{ not = {{ tag = "muted" }} }} ] }},
]

[lock.enter]
not = {{ key = "{}" }}

[lock.build]
lock = {{ domain = "world", verb = "build" }}
"#,
            hex(A),
            hex(B)
        );
        let locks = parse_lock_doc(&doc).unwrap();
        assert_eq!(locks.len(), 3);
        assert_eq!(
            locks[&Verb::Speak],
            LockExpr::AnyOf(vec![
                role("moderator"),
                LockExpr::AllOf(vec![
                    LockExpr::Member(hex(A)),
                    LockExpr::Not(Box::new(tag("muted")))
                ]),
            ])
        );
        assert_eq!(
            locks[&Verb::Build],
            LockExpr::Lock(lref("world", Verb::Build))
        );
    }

    #[test]
    fn canonical_json_round_trips() {
        let lock = LockExpr::AllOf(vec![
            LockExpr::Not(Box::new(tag("suspended"))),
            LockExpr::Lock(lref("room:stage", Verb::Speak)),
            LockExpr::Const(true),
        ]);
        let json = serde_json::to_string(&lock).unwrap();
        assert_eq!(
            json,
            r#"{"all-of":[{"not":{"tag":"suspended"}},{"lock":{"domain":"room:stage","verb":"speak"}},{"const":true}]}"#
        );
        let back: LockExpr = serde_json::from_str(&json).unwrap();
        assert_eq!(back, lock);
    }

    #[test]
    fn refuses_unknown_kinds_fields_and_verbs() {
        assert!(matches!(
            parse_lock_doc("[lock.speak]\neval = \"u(me/fn)\""),
            Err(LockError::Parse(_))
        ));
        assert!(matches!(
            parse_lock_doc("[lock.speak]\nlock = { domain = \"w\", verb = \"speak\", extra = 1 }"),
            Err(LockError::Parse(_))
        ));
        assert!(matches!(
            parse_lock_doc("[lock.teleport]\nconst = true"),
            Err(LockError::UnknownVerb(_))
        ));
        assert!(matches!(
            parse_lock_doc("[other]\nx = 1"),
            Err(LockError::Parse(_))
        ));
        let big = format!(
            "[lock.speak]\nrole = \"{}\"",
            "x".repeat(MAX_LOCK_DOC_BYTES)
        );
        assert_eq!(parse_lock_doc(&big), Err(LockError::TooLarge));
    }

    #[test]
    fn refuses_bad_names_keys_and_scopes() {
        assert_eq!(validate_lock(&role("")), Err(LockError::BadName));
        assert_eq!(
            validate_lock(&tag(&"t".repeat(MAX_NAME_BYTES + 1))),
            Err(LockError::BadName)
        );
        assert!(validate_lock(&tag(&"t".repeat(MAX_NAME_BYTES))).is_ok());
        assert_eq!(
            validate_lock(&LockExpr::Key("abc".into())),
            Err(LockError::BadKey("abc".into()))
        );
        assert_eq!(
            validate_lock(&LockExpr::Member("zz".repeat(32))),
            Err(LockError::BadKey("zz".repeat(32)))
        );
        assert_eq!(
            validate_lock(&LockExpr::Scope("root".into())),
            Err(LockError::UnknownScope("root".into()))
        );
        assert_eq!(
            validate_lock(&LockExpr::Lock(lref("", Verb::Enter))),
            Err(LockError::BadName)
        );
    }

    #[test]
    fn enforces_depth_and_node_bounds() {
        let mut deep = LockExpr::Const(true);
        for _ in 1..MAX_LOCK_DEPTH {
            deep = LockExpr::AllOf(vec![deep]);
        }
        assert_eq!(deep.depth(), MAX_LOCK_DEPTH);
        assert!(validate_lock(&deep).is_ok());
        assert_eq!(
            validate_lock(&LockExpr::AllOf(vec![deep])),
            Err(LockError::TooDeep)
        );

        let wide = LockExpr::AnyOf(vec![LockExpr::Const(false); MAX_LOCK_NODES - 1]);
        assert_eq!(wide.node_count(), MAX_LOCK_NODES);
        assert!(validate_lock(&wide).is_ok());
        let wider = LockExpr::AnyOf(vec![LockExpr::Const(false); MAX_LOCK_NODES]);
        assert_eq!(validate_lock(&wider), Err(LockError::TooManyNodes));
    }

    #[test]
    fn not_may_wrap_only_world_held_facts() {
        for ok in [
            LockExpr::Not(Box::new(tag("suspended"))),
            LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
                role("guest"),
                LockExpr::Key(hex(B)),
            ]))),
            LockExpr::Not(Box::new(LockExpr::Member(hex(A)))),
        ] {
            assert!(validate_lock(&ok).is_ok(), "{ok:?}");
        }
        for bad in [
            LockExpr::Not(Box::new(LockExpr::Scope("builder".into()))),
            LockExpr::Not(Box::new(LockExpr::AllOf(vec![
                tag("x"),
                LockExpr::Scope("chat".into()),
            ]))),
            LockExpr::Not(Box::new(LockExpr::Lock(lref("world", Verb::Enter)))),
            LockExpr::AllOf(vec![LockExpr::Not(Box::new(LockExpr::Not(Box::new(
                LockExpr::Scope("join".into()),
            ))))]),
        ] {
            assert_eq!(
                validate_lock(&bad),
                Err(LockError::NegatedPresentedFact),
                "{bad:?}"
            );
        }
        // Positive scope atoms are fine.
        assert!(validate_lock(&LockExpr::Scope("moderator".into())).is_ok());
    }

    #[test]
    fn evaluates_atoms_against_world_held_facts() {
        let mut f = facts(A);
        f.roles.insert("moderator".into());
        f.tags.insert("muted".into());
        f.members.insert(B);
        assert!(evaluate(&LockExpr::Key(hex(A)), &f, &NoLocks).admitted);
        assert!(evaluate(&LockExpr::Key(hex(A).to_uppercase()), &f, &NoLocks).admitted);
        assert!(!evaluate(&LockExpr::Key(hex(B)), &f, &NoLocks).admitted);
        assert!(evaluate(&role("moderator"), &f, &NoLocks).admitted);
        assert!(
            !evaluate(&role("owner"), &f, &NoLocks).admitted,
            "unknown role fails closed"
        );
        assert!(evaluate(&tag("muted"), &f, &NoLocks).admitted);
        assert!(evaluate(&LockExpr::Member(hex(B)), &f, &NoLocks).admitted);
        assert!(!evaluate(&LockExpr::Member(hex(A)), &f, &NoLocks).admitted);
        assert!(evaluate(&LockExpr::Scope("chat".into()), &f, &NoLocks).admitted);
        assert!(!evaluate(&LockExpr::Scope("builder".into()), &f, &NoLocks).admitted);
        f.scopes = None;
        assert!(
            !evaluate(&LockExpr::Scope("chat".into()), &f, &NoLocks).admitted,
            "no scopes fails closed"
        );
    }

    #[test]
    fn a_key_atom_passes_for_any_key_the_account_holds() {
        let mut f = facts(A);
        assert!(!evaluate(&LockExpr::Key(hex(B)), &f, &NoLocks).admitted);
        f.keys.insert(B);
        assert!(evaluate(&LockExpr::Key(hex(B)), &f, &NoLocks).admitted);
        assert!(evaluate(&LockExpr::Key(hex(A)), &f, &NoLocks).admitted);
    }

    #[test]
    fn empty_combinators_and_constants() {
        let f = facts(A);
        assert_eq!(
            evaluate(&LockExpr::AllOf(vec![]), &f, &NoLocks),
            Decision {
                admitted: true,
                deciding: None
            }
        );
        assert_eq!(
            evaluate(&LockExpr::AnyOf(vec![]), &f, &NoLocks),
            Decision {
                admitted: false,
                deciding: None
            }
        );
        assert!(evaluate(&LockExpr::Const(true), &f, &NoLocks).admitted);
        assert!(!evaluate(&LockExpr::Const(false), &f, &NoLocks).admitted);
    }

    #[test]
    fn a_ban_reads_as_everyone_except() {
        let lock = LockExpr::Not(Box::new(tag("suspended")));
        let mut f = facts(A);
        assert!(evaluate(&lock, &f, &NoLocks).admitted);
        f.tags.insert("suspended".into());
        let d = evaluate(&lock, &f, &NoLocks);
        assert!(!d.admitted);
        assert_eq!(
            d.deciding,
            Some(tag("suspended")),
            "the trace names the ban"
        );
    }

    #[test]
    fn refusal_trace_names_the_first_failing_atom() {
        let lock = LockExpr::AllOf(vec![role("member"), tag("verified"), LockExpr::Const(true)]);
        let mut f = facts(A);
        f.roles.insert("member".into());
        let d = evaluate(&lock, &f, &NoLocks);
        assert!(!d.admitted);
        assert_eq!(d.deciding, Some(tag("verified")));

        let any = LockExpr::AnyOf(vec![role("moderator"), tag("speaker")]);
        let d = evaluate(&any, &f, &NoLocks);
        assert!(!d.admitted);
        assert_eq!(
            d.deciding,
            Some(tag("speaker")),
            "a failed any-of names its last alternative"
        );
    }

    #[test]
    fn indirect_locks_follow_the_resolver_and_fail_closed_when_missing() {
        let mut locks = BTreeMap::new();
        locks.insert(lref("world", Verb::Speak), role("staff"));
        let lock = LockExpr::Lock(lref("world", Verb::Speak));
        let mut f = facts(A);
        assert!(!evaluate(&lock, &f, &locks).admitted);
        f.roles.insert("staff".into());
        assert!(evaluate(&lock, &f, &locks).admitted);
        let missing = LockExpr::Lock(lref("room:nowhere", Verb::Speak));
        let d = evaluate(&missing, &f, &locks);
        assert!(!d.admitted, "a missing target fails closed");
        assert_eq!(d.deciding, Some(missing));
    }

    #[test]
    fn hop_budget_bounds_evaluation_even_through_a_cycle() {
        // A cycle that slipped in through edits elsewhere still terminates.
        let mut locks = BTreeMap::new();
        locks.insert(
            lref("a", Verb::Enter),
            LockExpr::Lock(lref("b", Verb::Enter)),
        );
        locks.insert(
            lref("b", Verb::Enter),
            LockExpr::Lock(lref("a", Verb::Enter)),
        );
        let d = evaluate(&LockExpr::Lock(lref("a", Verb::Enter)), &facts(A), &locks);
        assert!(!d.admitted);

        // A chain of exactly the budget passes; one more hop fails closed.
        let mut chain = BTreeMap::new();
        for i in 0..MAX_INDIRECT_HOPS {
            chain.insert(
                lref(&format!("d{i}"), Verb::Enter),
                LockExpr::Lock(lref(&format!("d{}", i + 1), Verb::Enter)),
            );
        }
        chain.insert(
            lref(&format!("d{MAX_INDIRECT_HOPS}"), Verb::Enter),
            LockExpr::Const(true),
        );
        let start = LockExpr::Lock(lref("d1", Verb::Enter));
        assert!(
            evaluate(&start, &facts(A), &chain).admitted,
            "d1..d4 is within budget"
        );
        let too_long = LockExpr::Lock(lref("d0", Verb::Enter));
        assert!(
            !evaluate(&too_long, &facts(A), &chain).admitted,
            "d0..d4 exceeds the budget"
        );
    }

    #[test]
    fn validate_references_refuses_cycles_and_long_chains() {
        let mut locks = BTreeMap::new();
        locks.insert(
            lref("b", Verb::Enter),
            LockExpr::Lock(lref("c", Verb::Enter)),
        );
        locks.insert(
            lref("c", Verb::Enter),
            LockExpr::Lock(lref("a", Verb::Enter)),
        );
        // Saving a -> b closes a -> b -> c -> a.
        let saving = lref("a", Verb::Enter);
        assert_eq!(
            validate_references(&saving, &LockExpr::Lock(lref("b", Verb::Enter)), &locks),
            Err(LockError::Cycle(lref("a", Verb::Enter)))
        );
        // A self reference is a cycle.
        assert_eq!(
            validate_references(&saving, &LockExpr::Lock(saving.clone()), &NoLocks),
            Err(LockError::Cycle(saving.clone()))
        );
        // Referencing a missing lock is allowed.
        assert!(
            validate_references(&saving, &LockExpr::Lock(lref("zz", Verb::Enter)), &NoLocks)
                .is_ok()
        );
        // Diamond shapes are not cycles.
        let mut diamond = BTreeMap::new();
        diamond.insert(
            lref("b", Verb::Enter),
            LockExpr::Lock(lref("d", Verb::Enter)),
        );
        diamond.insert(
            lref("c", Verb::Enter),
            LockExpr::Lock(lref("d", Verb::Enter)),
        );
        diamond.insert(lref("d", Verb::Enter), LockExpr::Const(true));
        let both = LockExpr::AllOf(vec![
            LockExpr::Lock(lref("b", Verb::Enter)),
            LockExpr::Lock(lref("c", Verb::Enter)),
        ]);
        assert!(validate_references(&saving, &both, &diamond).is_ok());
        // A chain longer than the hop budget is refused at save.
        let mut chain = BTreeMap::new();
        for i in 1..=MAX_INDIRECT_HOPS {
            chain.insert(
                lref(&format!("d{i}"), Verb::Enter),
                LockExpr::Lock(lref(&format!("d{}", i + 1), Verb::Enter)),
            );
        }
        assert_eq!(
            validate_references(&saving, &LockExpr::Lock(lref("d1", Verb::Enter)), &chain),
            Err(LockError::TooManyHops)
        );
    }

    #[test]
    fn error_codes_are_stable_and_distinct() {
        let all = [
            LockError::Parse(String::new()),
            LockError::TooLarge,
            LockError::UnknownVerb(String::new()),
            LockError::TooDeep,
            LockError::TooManyNodes,
            LockError::BadName,
            LockError::BadKey(String::new()),
            LockError::UnknownScope(String::new()),
            LockError::NegatedPresentedFact,
            LockError::Cycle(lref("x", Verb::Enter)),
            LockError::TooManyHops,
        ];
        let codes: BTreeSet<&str> = all.iter().map(LockError::code).collect();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|c| c.starts_with("lock.")));
    }

    #[test]
    fn check_name_rejects_whitespace_and_controls_and_accepts_valid_names() {
        // Oracle: role, tag, and domain names must reject empty, overlong,
        // whitespace-only, leading/trailing whitespace, and ASCII/Unicode
        // control characters with LockError::BadName while allowing normal names.
        for bad in [
            "   ", " mod", "mod ", "a\nb", "a\rb", "a\0b", "a\tb", "\u{0085}",
        ] {
            assert_eq!(
                validate_lock(&role(bad)),
                Err(LockError::BadName),
                "{bad:?}"
            );
            assert_eq!(validate_lock(&tag(bad)), Err(LockError::BadName), "{bad:?}");
            assert_eq!(
                validate_lock(&LockExpr::Lock(lref(bad, Verb::Enter))),
                Err(LockError::BadName),
                "{bad:?}"
            );
        }
        for ok in ["moderator", "room:stage", "mod-1"] {
            assert!(validate_lock(&role(ok)).is_ok(), "{ok:?}");
            assert!(validate_lock(&tag(ok)).is_ok(), "{ok:?}");
            assert!(
                validate_lock(&LockExpr::Lock(lref(ok, Verb::Enter))).is_ok(),
                "{ok:?}"
            );
        }
    }

    #[test]
    fn stored_locks_keep_the_length_only_name_check() {
        for name in ["   ", " mod", "mod ", "a\nb", "a\0b", "\u{0085}"] {
            for lock in [
                role(name),
                tag(name),
                LockExpr::Lock(lref(name, Verb::Enter)),
                LockExpr::AllOf(vec![LockExpr::Not(Box::new(role(name)))]),
            ] {
                assert_eq!(validate_lock(&lock), Err(LockError::BadName), "{lock:?}");
                assert_eq!(validate_stored_lock(&lock), Ok(()), "{lock:?}");
            }
        }
        // Every other rule still applies to a stored lock.
        assert_eq!(validate_stored_lock(&role("")), Err(LockError::BadName));
        assert_eq!(
            validate_stored_lock(&tag(&"t".repeat(MAX_NAME_BYTES + 1))),
            Err(LockError::BadName)
        );
        assert_eq!(
            validate_stored_lock(&LockExpr::Not(Box::new(LockExpr::Scope("join".into())))),
            Err(LockError::NegatedPresentedFact)
        );
    }

    #[test]
    fn deciding_trace_matches_any_of_and_empty_combinator_contract() {
        // Oracle: Decision::deciding returns the last failing alternative for
        // AnyOf refusal, and None when the deciding branch is an empty AllOf or
        // AnyOf (including Not(AllOf([])) and Not(AnyOf([]))).
        let f = facts(A);
        let any = LockExpr::AnyOf(vec![role("a"), role("b")]);
        assert_eq!(
            evaluate(&any, &f, &NoLocks),
            Decision {
                admitted: false,
                deciding: Some(role("b")),
            }
        );
        assert_eq!(
            evaluate(
                &LockExpr::Not(Box::new(LockExpr::AllOf(vec![]))),
                &f,
                &NoLocks
            ),
            Decision {
                admitted: false,
                deciding: None,
            }
        );
        assert_eq!(
            evaluate(
                &LockExpr::Not(Box::new(LockExpr::AnyOf(vec![]))),
                &f,
                &NoLocks
            ),
            Decision {
                admitted: true,
                deciding: None,
            }
        );
        assert_eq!(
            evaluate(&LockExpr::AnyOf(vec![]), &f, &NoLocks),
            Decision {
                admitted: false,
                deciding: None,
            }
        );
        assert_eq!(
            evaluate(&LockExpr::AllOf(vec![]), &f, &NoLocks),
            Decision {
                admitted: true,
                deciding: None,
            }
        );
    }
}
