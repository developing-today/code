//! Query feeds for live graph subscriptions (`GraphSub v1`, `IDEA-0505`,
//! #21460, second slice).
//!
//! [`super::live_sub`] is the subscription core: a [`LiveSubHost`] keeps
//! one support-counted view per visibility key and turns committed
//! [`Change`]s into chained delta batches, credit-paced delivery, resume
//! and gap resets. It deliberately knows nothing about queries. This
//! module is the binding that feeds it: a [`QueryFeed`] holds one
//! conjunctive [`Query`] under one caller scope, evaluates it with
//! [`query::run`] under the caller's [`GraphReadPolicy`], and on each
//! [`QueryFeed::refresh`] commits only what changed since the last
//! evaluation.
//!
//! - **Rows.** A result row's key is its projected terms, each as
//!   canonical CBOR behind a 4-byte length ([`row_key`],
//!   [`decode_row_key`]); the value is empty, because the key already
//!   carries the row.
//! - **Supports.** Every distinct match that produces a row is one
//!   [`Support`]. A single-pattern match is the matched record's digest and
//!   index; a join's support is a BLAKE3 digest over every matched
//!   (record, index) pair in pattern order, at index 0 ([`support_of`]).
//!   Two subjects producing one projected row are two supports, so losing
//!   one is an update and losing both a retraction.
//! - **Visibility.** The view key is BLAKE3 over the caller's scope (the
//!   capability scope and writer set, already derived and verified) and
//!   the query's digest ([`query_vis_key`]), so only subscribers with the
//!   same scope and the same query share a view.
//! - **Authority changes.** When the policy's
//!   [`GraphReadPolicy::authority_generation`] moves, the feed commits the
//!   new result first and then bumps the view's policy epoch. Every
//!   subscriber of the view is gap-reset before it can read the batch
//!   that crossed the policy change, and re-snapshots the new result.
//!
//! One feed owns one view: run at most one [`QueryFeed`] per visibility
//! key on a host. Feeds with unambiguous support identities maintain only
//! matches touched by changed assertions; duplicate support identities and
//! authority changes retain the full-evaluation path. A [`FeedDriver`]
//! wires feeds to the store's commit path: the store commits each
//! assertion batch once, and the driver refreshes every registered feed
//! against the committed snapshot, so no caller hand-carries snapshots
//! from a commit to its feeds.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::cursor::{AssertionRef, Frontier};
use super::live_sub::{self, CausalWatermark, Change, LiveSubHost, Support, VisKey};
use super::query::{
    self, ByteTriplePattern, GraphReadPolicy, MAX_PATTERNS, Matched, PatternScanPage, Profile,
    Query, QueryError, Snapshot, TermPattern, TriplePattern, TriplePatternSource, Variable,
    canonical_term_bytes,
};
use super::term::Term;
use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::HashProfile;
use crate::signed_envelope::LogicalGraphId;

const VIS_DOMAIN: &[u8] = b"id/graph-sub/v1/query-view\0";
const JOIN_DOMAIN: &[u8] = b"id/graph-sub/v1/join-support\0";
/// Version tag for serialized [`SubQuerySpec`] payloads in `SubRegister::query_ir`.
pub const SUB_QUERY_SPEC_VERSION: u16 = 1;
const POSTCARD_SPEC_WIRE_VERSION: u8 = 1;

/// Thread-safe [`GraphReadPolicy`] usable across multi-threaded hosts (`id-store`, `id-web`).
pub trait GraphReadPolicySync: GraphReadPolicy + Send + Sync {}

impl<T: GraphReadPolicy + Send + Sync + ?Sized> GraphReadPolicySync for T {}

/// Why a feed could not refresh. A failed refresh commits nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// Evaluating the query failed.
    Query(QueryError),
    /// The result holds more rows than the feed allows.
    TooManyRows {
        /// The feed's bound.
        limit: usize,
    },
    /// A term or row key could not be encoded or decoded.
    Encoding,
    /// The subscription host refused the commit.
    Host(live_sub::SubError),
}

impl FeedError {
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Query(e) => e.class(),
            Self::TooManyRows { .. } => "too_many_rows",
            Self::Encoding => "encoding",
            Self::Host(_) => "sub_host",
        }
    }
}

impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(e) => write!(f, "query feed: {e}"),
            Self::TooManyRows { limit } => write!(f, "result exceeds {limit} rows"),
            Self::Encoding => f.write_str("a term or row key could not be encoded"),
            Self::Host(e) => write!(f, "subscription host: {e}"),
        }
    }
}

impl std::error::Error for FeedError {}

impl From<QueryError> for FeedError {
    fn from(e: QueryError) -> Self {
        Self::Query(e)
    }
}

impl From<live_sub::SubError> for FeedError {
    fn from(e: live_sub::SubError) -> Self {
        Self::Host(e)
    }
}

/// The visibility key of `query` under a caller `scope`.
#[must_use]
pub fn query_vis_key(scope: &[u8; 32], query: &Query) -> VisKey {
    let mut hasher = blake3::Hasher::new();
    hasher.update(VIS_DOMAIN);
    hasher.update(scope);
    hasher.update(&query.digest());
    *hasher.finalize().as_bytes()
}

/// A row key: each projected term as canonical CBOR behind its 4-byte
/// big-endian length.
///
/// # Errors
///
/// [`FeedError::Encoding`] if a term cannot be encoded.
pub fn row_key(values: &[Term]) -> Result<Vec<u8>, FeedError> {
    let mut key = Vec::new();
    for term in values {
        let bytes = term.to_bytes().map_err(|_e| FeedError::Encoding)?;
        let len = u32::try_from(bytes.len()).map_err(|_e| FeedError::Encoding)?;
        key.extend_from_slice(&len.to_be_bytes());
        key.extend_from_slice(&bytes);
    }
    Ok(key)
}

/// The projected terms a [`row_key`] holds.
///
/// # Errors
///
/// [`FeedError::Encoding`] if the key is truncated or a term does not
/// decode.
pub fn decode_row_key(key: &[u8]) -> Result<Vec<Term>, FeedError> {
    let mut terms = Vec::new();
    let mut rest = key;
    while !rest.is_empty() {
        let (len, tail) = rest.split_at_checked(4).ok_or(FeedError::Encoding)?;
        let len = u32::from_be_bytes(len.try_into().map_err(|_e| FeedError::Encoding)?);
        let len = usize::try_from(len).map_err(|_e| FeedError::Encoding)?;
        let (bytes, tail) = tail.split_at_checked(len).ok_or(FeedError::Encoding)?;
        terms.push(Term::from_bytes(bytes).map_err(|_e| FeedError::Encoding)?);
        rest = tail;
    }
    Ok(terms)
}

/// The support one match contributes to its row.
#[must_use]
pub fn support_of(matched: &[Matched]) -> Support {
    if let [single] = matched {
        return Support {
            envelope: *single.record.content_id().digest(),
            index: single.index,
        };
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(JOIN_DOMAIN);
    for m in matched {
        hasher.update(m.record.content_id().digest());
        hasher.update(&m.index.to_be_bytes());
    }
    Support {
        envelope: *hasher.finalize().as_bytes(),
        index: 0,
    }
}

type Rows = BTreeMap<Vec<u8>, BTreeSet<Support>>;

/// What one [`QueryFeed::refresh`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedOutcome {
    /// The view's head after the commit, or `None` when nothing visible
    /// changed.
    pub head: Option<CausalWatermark>,
    /// Supports that appeared.
    pub asserted: usize,
    /// Supports that went away.
    pub withdrawn: usize,
    /// Whether the policy's authority changed, so every subscriber of the
    /// view was gap-reset.
    pub policy_reset: bool,
}

/// Typed wire specification carried in `SubRegister::query_ir` (`GraphSub v1` / M1d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubQuerySpec {
    /// Wire specification version ([`SUB_QUERY_SPEC_VERSION`]).
    pub version: u16,
    /// Conjunctive query (`1..=MAX_PATTERNS` patterns and projection).
    pub query: Query,
    /// Optional row cap requested by the subscriber (clamped by host policy).
    pub max_rows: Option<u32>,
    /// Optional explicit logical graph scope hint.
    pub graph_scope: Option<[u8; 32]>,
}

#[derive(Serialize, Deserialize)]
enum WireTermPattern {
    Exact(Vec<u8>),
    Var(String),
}

#[derive(Serialize, Deserialize)]
struct WireTriplePattern {
    graph: Option<[u8; 32]>,
    subject: Option<WireTermPattern>,
    predicate: Option<WireTermPattern>,
    object: Option<WireTermPattern>,
}

#[derive(Serialize, Deserialize)]
struct WireSubQuerySpec {
    version: u16,
    patterns: Vec<WireTriplePattern>,
    projection: Vec<String>,
    limit: Option<u32>,
    max_rows: Option<u32>,
    graph_scope: Option<[u8; 32]>,
}

impl SubQuerySpec {
    /// Constructs a [`SubQuerySpec`] wrapping `query` at [`SUB_QUERY_SPEC_VERSION`].
    #[must_use]
    pub const fn new(query: Query) -> Self {
        Self {
            version: SUB_QUERY_SPEC_VERSION,
            query,
            max_rows: None,
            graph_scope: None,
        }
    }
    /// Sets the requested row cap.
    #[must_use]
    pub const fn with_max_rows(mut self, max_rows: u32) -> Self {
        self.max_rows = Some(max_rows);
        self
    }
    /// Sets an explicit logical graph scope hint.
    #[must_use]
    pub const fn with_graph_scope(mut self, graph: [u8; 32]) -> Self {
        self.graph_scope = Some(graph);
        self
    }

    /// Validates version, pattern bounds, term encoding, projection variables, and ceilings.
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    pub fn validate(&self) -> Result<(), FeedError> {
        if self.version != SUB_QUERY_SPEC_VERSION {
            return Err(FeedError::Encoding);
        }
        if self.query.patterns.is_empty() || self.query.patterns.len() > MAX_PATTERNS {
            return Err(FeedError::Query(QueryError::InvalidPattern(
                "invalid pattern count",
            )));
        }
        if self.query.limit == Some(0) || self.max_rows == Some(0) {
            return Err(FeedError::Query(QueryError::InvalidPattern(
                "limit must be >= 1",
            )));
        }
        let mut bound = BTreeSet::new();
        for p in &self.query.patterns {
            for pos in [&p.subject, &p.predicate, &p.object] {
                match pos {
                    None => {}
                    Some(TermPattern::Exact(t)) => {
                        let _ = canonical_term_bytes(t)?;
                    }
                    Some(TermPattern::Var(v)) => {
                        bound.insert(v.name().to_owned());
                    }
                }
            }
        }
        if !self
            .query
            .projection
            .iter()
            .all(|v| bound.contains(v.name()))
        {
            return Err(FeedError::Query(QueryError::InvalidPattern(
                "unbound projection var",
            )));
        }
        Ok(())
    }

    fn to_wire(&self) -> Result<WireSubQuerySpec, FeedError> {
        self.validate()?;
        let enc_p = |pos: Option<&TermPattern>| -> Result<Option<WireTermPattern>, FeedError> {
            Ok(match pos {
                None => None,
                Some(TermPattern::Exact(t)) => {
                    Some(WireTermPattern::Exact(canonical_term_bytes(t)?))
                }
                Some(TermPattern::Var(v)) => Some(WireTermPattern::Var(v.name().to_owned())),
            })
        };
        let patterns = self
            .query
            .patterns
            .iter()
            .map(|p| {
                Ok(WireTriplePattern {
                    graph: p.graph.map(|g| *g.as_bytes()),
                    subject: enc_p(p.subject.as_ref())?,
                    predicate: enc_p(p.predicate.as_ref())?,
                    object: enc_p(p.object.as_ref())?,
                })
            })
            .collect::<Result<Vec<_>, FeedError>>()?;
        Ok(WireSubQuerySpec {
            version: self.version,
            patterns,
            projection: self
                .query
                .projection
                .iter()
                .map(|v| v.name().to_owned())
                .collect(),
            limit: self.query.limit,
            max_rows: self.max_rows,
            graph_scope: self.graph_scope,
        })
    }

    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    fn from_wire(w: WireSubQuerySpec) -> Result<Self, FeedError> {
        let dec_p = |pos: Option<WireTermPattern>| -> Result<Option<TermPattern>, FeedError> {
            Ok(match pos {
                None => None,
                Some(WireTermPattern::Exact(r)) => Some(TermPattern::Exact(
                    Term::from_bytes(&r).map_err(|_| FeedError::Encoding)?,
                )),
                Some(WireTermPattern::Var(n)) => Some(TermPattern::Var(
                    Variable::new(&n).map_err(|_| FeedError::Encoding)?,
                )),
            })
        };
        let patterns = w
            .patterns
            .into_iter()
            .map(|p| {
                Ok(TriplePattern {
                    graph: p.graph.map(LogicalGraphId::new),
                    subject: dec_p(p.subject)?,
                    predicate: dec_p(p.predicate)?,
                    object: dec_p(p.object)?,
                })
            })
            .collect::<Result<Vec<_>, FeedError>>()?;
        let projection = w
            .projection
            .iter()
            .map(|n| Variable::new(n).map_err(|_| FeedError::Encoding))
            .collect::<Result<Vec<_>, _>>()?;
        let spec = Self {
            version: w.version,
            query: Query {
                patterns,
                projection,
                limit: w.limit,
                cursor: None,
            },
            max_rows: w.max_rows,
            graph_scope: w.graph_scope,
        };
        spec.validate()?;
        Ok(spec)
    }

    /// Encodes as canonical CBOR (`[version, patterns, projection, limit, max_rows, graph_scope]`).
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn encode_cbor(&self) -> Result<Vec<u8>, FeedError> {
        let w = self.to_wire()?;
        let ep = |p: Option<&WireTermPattern>| match p {
            None => Value::Null,
            Some(WireTermPattern::Exact(b)) => {
                Value::Array(vec![Value::UInt(0), Value::Bytes(b.clone())])
            }
            Some(WireTermPattern::Var(v)) => {
                Value::Array(vec![Value::UInt(1), Value::Text(v.clone())])
            }
        };
        let pats = w
            .patterns
            .iter()
            .map(|p| {
                Value::Array(vec![
                    p.graph.map_or(Value::Null, |g| Value::Bytes(g.to_vec())),
                    ep(p.subject.as_ref()),
                    ep(p.predicate.as_ref()),
                    ep(p.object.as_ref()),
                ])
            })
            .collect();
        encode_canonical(&Value::Array(vec![
            Value::UInt(u64::from(w.version)),
            Value::Array(pats),
            Value::Array(w.projection.into_iter().map(Value::Text).collect()),
            w.limit.map_or(Value::Null, |l| Value::UInt(u64::from(l))),
            w.max_rows
                .map_or(Value::Null, |m| Value::UInt(u64::from(m))),
            w.graph_scope
                .map_or(Value::Null, |g| Value::Bytes(g.to_vec())),
        ]))
        .map_err(|_| FeedError::Encoding)
    }

    /// Decodes a canonical CBOR [`SubQuerySpec`].
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    #[allow(clippy::map_err_ignore)]
    // intentional discard - see #30150
    // The wire quad is destructured as [g, s, p, o] (graph, subject,
    // predicate, object): the single letters are the quad notation the
    // wire format and the rest of the graph code use, and each binding
    // is consumed within a few lines.
    #[allow(clippy::many_single_char_names)]
    pub fn decode_cbor(bytes: &[u8]) -> Result<Self, FeedError> {
        let Value::Array(items) = decode_canonical(bytes).map_err(|_| FeedError::Encoding)? else {
            return Err(FeedError::Encoding);
        };
        let [
            Value::UInt(ver),
            Value::Array(rp),
            Value::Array(rj),
            rl,
            rm,
            rs,
        ] = items.as_slice()
        else {
            return Err(FeedError::Encoding);
        };
        let dp = |v: &Value| match v {
            Value::Null => Ok(None),
            Value::Array(a) => match a.as_slice() {
                [Value::UInt(0), Value::Bytes(b)] => Ok(Some(WireTermPattern::Exact(b.clone()))),
                [Value::UInt(1), Value::Text(n)] => Ok(Some(WireTermPattern::Var(n.clone()))),
                _ => Err(FeedError::Encoding),
            },
            _ => Err(FeedError::Encoding),
        };
        let patterns = rp
            .iter()
            .map(|e| {
                let Value::Array(f) = e else {
                    return Err(FeedError::Encoding);
                };
                let [g, s, p, o] = f.as_slice() else {
                    return Err(FeedError::Encoding);
                };
                let graph = match g {
                    Value::Null => None,
                    Value::Bytes(b) => {
                        Some(b.as_slice().try_into().map_err(|_| FeedError::Encoding)?)
                    }
                    _ => return Err(FeedError::Encoding),
                };
                Ok(WireTriplePattern {
                    graph,
                    subject: dp(s)?,
                    predicate: dp(p)?,
                    object: dp(o)?,
                })
            })
            .collect::<Result<Vec<_>, FeedError>>()?;
        let projection = rj
            .iter()
            .map(|v| match v {
                Value::Text(s) => Ok(s.clone()),
                _ => Err(FeedError::Encoding),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let du = |v: &Value| match v {
            Value::Null => Ok(None),
            Value::UInt(n) => Ok(Some(u32::try_from(*n).map_err(|_| FeedError::Encoding)?)),
            _ => Err(FeedError::Encoding),
        };
        let graph_scope = match rs {
            Value::Null => None,
            Value::Bytes(b) => Some(b.as_slice().try_into().map_err(|_| FeedError::Encoding)?),
            _ => return Err(FeedError::Encoding),
        };
        Self::from_wire(WireSubQuerySpec {
            version: u16::try_from(*ver).map_err(|_| FeedError::Encoding)?,
            patterns,
            projection,
            limit: du(rl)?,
            max_rows: du(rm)?,
            graph_scope,
        })
    }

    /// Encodes as version-prefixed postcard (`[1] || postcard(WireSubQuerySpec)`).
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn encode_postcard(&self) -> Result<Vec<u8>, FeedError> {
        let mut out = vec![POSTCARD_SPEC_WIRE_VERSION];
        out.extend_from_slice(
            &postcard::to_allocvec(&self.to_wire()?).map_err(|_| FeedError::Encoding)?,
        );
        Ok(out)
    }

    /// Decodes a version-prefixed postcard [`SubQuerySpec`].
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn decode_postcard(bytes: &[u8]) -> Result<Self, FeedError> {
        let (&tag, body) = bytes.split_first().ok_or(FeedError::Encoding)?;
        if tag != POSTCARD_SPEC_WIRE_VERSION {
            return Err(FeedError::Encoding);
        }
        let (wire, rest): (WireSubQuerySpec, &[u8]) =
            postcard::take_from_bytes(body).map_err(|_| FeedError::Encoding)?;
        if !rest.is_empty() {
            return Err(FeedError::Encoding);
        }
        Self::from_wire(wire)
    }

    /// Canonical wire encoding (canonical CBOR).
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    pub fn encode(&self) -> Result<Vec<u8>, FeedError> {
        self.encode_cbor()
    }

    /// Decodes either canonical CBOR or version-1 postcard.
    ///
    /// # Errors
    ///
    /// [`FeedError::Encoding`] or [`FeedError::Query`].
    pub fn decode(bytes: &[u8]) -> Result<Self, FeedError> {
        match bytes.first().copied() {
            Some(POSTCARD_SPEC_WIRE_VERSION) => Self::decode_postcard(bytes),
            Some(_) => Self::decode_cbor(bytes),
            None => Err(FeedError::Encoding),
        }
    }
}

/// One query held open under one caller scope, feeding a view on a
/// [`LiveSubHost`].
#[derive(Debug, Clone)]
pub struct QueryFeed {
    query: Query,
    vis_key: VisKey,
    max_rows: usize,
    rows: Rows,
    previous_assertions: Option<Vec<query::StoredAssertion>>,
    authority: Option<u64>,
}

impl QueryFeed {
    /// A feed for `query` under `scope`, refusing results of more than
    /// `max_rows` matches. Nothing is committed until the first
    /// [`QueryFeed::refresh`].
    #[must_use]
    pub fn new(scope: &[u8; 32], query: Query, max_rows: usize) -> Self {
        let vis_key = query_vis_key(scope, &query);
        Self {
            query,
            vis_key,
            max_rows,
            rows: Rows::new(),
            previous_assertions: None,
            authority: None,
        }
    }

    /// The underlying conjunctive query.
    #[must_use]
    pub const fn query(&self) -> &Query {
        &self.query
    }

    /// The view key subscribers register with.
    #[must_use]
    pub const fn vis_key(&self) -> VisKey {
        self.vis_key
    }

    /// Maximum rows allowed in the materialized live view.
    #[must_use]
    pub const fn max_rows(&self) -> usize {
        self.max_rows
    }

    /// The rows as of the last refresh, keyed by [`row_key`], with how
    /// many supports each has.
    #[must_use]
    pub fn rows(&self) -> Vec<(Vec<u8>, usize)> {
        self.rows
            .iter()
            .map(|(key, supports)| (key.clone(), supports.len()))
            .collect()
    }

    /// Refreshes the query against `snapshot` under `policy` and commits
    /// the difference to the feed's view on `host`. Queries without ambiguous
    /// support identities evaluate only assertions and join matches touched
    /// since the previous refresh; authority changes use a full evaluation.
    ///
    /// # Errors
    ///
    /// [`FeedError::Query`], [`FeedError::TooManyRows`] or
    /// [`FeedError::Encoding`] before anything is committed, and
    /// [`FeedError::Host`] if the host refuses the commit.
    pub fn refresh(
        &mut self,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let generation = policy.authority_generation();
        let initial_seed = self.authority.is_none();
        let policy_reset = self.authority.is_some_and(|prev| prev != generation);
        let next = if !policy_reset && !self.query.patterns.is_empty() {
            match &self.previous_assertions {
                Some(previous)
                    if !snapshot.has_duplicate_supports()
                        && !previous_supports_are_duplicated(previous) =>
                {
                    if self.query.patterns.len() == 1 {
                        evaluate_single_pattern_delta(
                            &self.query,
                            &self.rows,
                            previous,
                            snapshot,
                            policy,
                            profile,
                            self.max_rows,
                        )?
                    } else {
                        evaluate_multi_pattern_delta(
                            &self.query,
                            &self.rows,
                            previous,
                            snapshot,
                            policy,
                            profile,
                            self.max_rows,
                        )?
                    }
                }
                Some(_) | None => evaluate(&self.query, snapshot, policy, profile, self.max_rows)?,
            }
        } else {
            evaluate(&self.query, snapshot, policy, profile, self.max_rows)?
        };
        let outcome = self.commit_next_rows(next, generation, initial_seed, policy_reset, host)?;
        self.previous_assertions = Some(snapshot.stored_assertions());
        Ok(outcome)
    }

    /// Snapshot-free refresh evaluating `query` directly against a [`TriplePatternSource`].
    ///
    /// # Errors
    ///
    /// [`FeedError`] on query failure, row ceiling overflow, encoding error, or host error.
    pub fn refresh_with_source(
        &mut self,
        source: &dyn TriplePatternSource,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let (generation, initial_seed) = (policy.authority_generation(), self.authority.is_none());
        let policy_reset = self.authority.is_some_and(|prev| prev != generation);
        let next = evaluate_source(&self.query, source, policy, profile, self.max_rows)?;
        self.commit_next_rows(next, generation, initial_seed, policy_reset, host)
    }

    /// Snapshot-free incremental refresh driven directly from `(added, removed)` assertion deltas
    /// plus a post-commit [`TriplePatternSource`].
    ///
    /// # Errors
    ///
    /// [`FeedError`] on query failure, row ceiling overflow, encoding error, or host error.
    pub fn refresh_delta_batch(
        &mut self,
        added: &[query::StoredAssertion],
        removed: &[query::StoredAssertion],
        source: &dyn TriplePatternSource,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let (generation, initial_seed) = (policy.authority_generation(), self.authority.is_none());
        let policy_reset = self.authority.is_some_and(|prev| prev != generation);
        let next = if initial_seed || policy_reset || self.query.patterns.is_empty() {
            evaluate_source(&self.query, source, policy, profile, self.max_rows)?
        } else if added.is_empty() && removed.is_empty() {
            self.rows.clone()
        } else if delta_has_collision(added, removed, source, policy)? {
            evaluate_source(&self.query, source, policy, profile, self.max_rows)?
        } else if self.query.patterns.len() == 1 {
            evaluate_single_pattern_delta_source(
                &self.query,
                &self.rows,
                added,
                removed,
                source,
                policy,
                profile,
                self.max_rows,
            )?
        } else {
            evaluate_multi_pattern_delta_source(
                &self.query,
                &self.rows,
                added,
                removed,
                source,
                policy,
                profile,
                self.max_rows,
            )?
        };
        self.commit_next_rows(next, generation, initial_seed, policy_reset, host)
    }

    fn commit_next_rows(
        &mut self,
        next: Rows,
        generation: u64,
        initial_seed: bool,
        policy_reset: bool,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let changes = diff(&self.rows, &next);
        self.commit_evaluated_rows(next, changes, generation, initial_seed, policy_reset, host)
    }

    fn commit_evaluated_rows(
        &mut self,
        next: Rows,
        changes: Vec<Change>,
        generation: u64,
        initial_seed: bool,
        policy_reset: bool,
        host: &mut LiveSubHost,
    ) -> Result<FeedOutcome, FeedError> {
        let asserted = changes
            .iter()
            .filter(|c| matches!(c, Change::Assert { .. }))
            .count();
        let withdrawn = changes.len() - asserted;
        if initial_seed {
            host.sync_policy_epoch(&self.vis_key, generation);
        }
        let head = host.commit(self.vis_key, changes)?;
        self.rows = next;
        if policy_reset {
            host.sync_policy_epoch(&self.vis_key, generation);
        }
        self.authority = Some(generation);
        Ok(FeedOutcome {
            head,
            asserted,
            withdrawn,
            policy_reset,
        })
    }
}

/// One committed assertion's store identity: its graph, its record's
/// digest and its position in that record — the identity
/// [`Snapshot::new`](query::Snapshot::new) dedups by, so a signed record's
/// assertion slot is one store entry however often it is committed.
const fn assertion_identity(assertion: &query::StoredAssertion) -> ([u8; 32], [u8; 32], u32) {
    (
        *assertion.graph.as_bytes(),
        *assertion.record.content_id().digest(),
        assertion.index,
    )
}

struct DrivenFeed {
    feed: QueryFeed,
    policy: Box<dyn GraphReadPolicy>,
    profile: Profile,
}

/// The store commit path for query feeds: one committed assertion set
/// plus every [`QueryFeed`] registered against it.
///
/// A store commits assertions in batches (records arriving, records
/// withdrawn). Today each caller had to rebuild a [`query::Snapshot`]
/// from the new set and hand it to every feed's
/// [`QueryFeed::refresh`] itself; miss one feed and its view silently
/// serves a stale frontier. The driver owns that wiring: [`commit`]
/// applies the batch to the committed set once, builds the committed
/// snapshot, and refreshes every registered feed against it, in
/// registration order.
///
/// - **Commit first, refresh second.** The batch is applied to the
///   committed set before any feed runs, and a feed's failure never
///   rolls the store back: the per-feed results are returned in
///   registration order and one feed's [`FeedError`] does not stop the
///   feeds after it. A failed refresh commits nothing to that feed's
///   view (see [`QueryFeed::refresh`]), so the feed still diffs from
///   its last good state on the next commit — no resync is owed.
/// - **Identity.** Assertions are keyed by [`assertion_identity`]:
///   committing an assertion whose slot already exists replaces the
///   stored one, and a removal matches by identity alone, whatever
///   triple the caller passes. Re-committing an identical batch is
///   therefore a no-op refresh: every outcome reports no changes.
/// - **Policy-only changes.** [`refresh_all`](Self::refresh_all) is a
///   commit of an empty batch: feeds re-evaluate under their policies
///   as they now stand, which is how an authority-generation move
///   reaches the views (a gap reset per feed whose generation moved).
///
/// One driver owns one store's feeds: run at most one driver per
/// committed set, and at most one feed per visibility key across all
/// drivers on a host, as with bare [`QueryFeed`]s.
pub struct FeedDriver {
    assertions: Vec<query::StoredAssertion>,
    feeds: Vec<DrivenFeed>,
}

impl std::fmt::Debug for FeedDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FeedDriver")
            .field("assertion_count", &self.assertions.len())
            .field("feed_count", &self.feeds.len())
            .finish()
    }
}

impl FeedDriver {
    /// An empty committed set with no feeds.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            assertions: Vec::new(),
            feeds: Vec::new(),
        }
    }

    /// Registers `feed` to be refreshed on every commit, under `policy`
    /// and `profile`. Returns the feed's visibility key, the key
    /// subscribers register with on the host.
    pub fn register(
        &mut self,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicy>,
        profile: Profile,
    ) -> VisKey {
        let vis_key = feed.vis_key();
        self.feeds.push(DrivenFeed {
            feed,
            policy,
            profile,
        });
        vis_key
    }

    /// How many feeds each commit refreshes.
    #[must_use]
    pub const fn feed_count(&self) -> usize {
        self.feeds.len()
    }

    /// The registered feed holding `vis_key`, if any — for inspecting
    /// a feed's materialized rows between commits. Feeds are driven
    /// only through [`commit`](Self::commit); there is no mutable
    /// access, so a caller cannot refresh one feed out of band and
    /// leave the driver's committed state behind it.
    #[must_use]
    pub fn feed(&self, vis_key: &VisKey) -> Option<&QueryFeed> {
        self.feeds
            .iter()
            .find(|driven| driven.feed.vis_key() == *vis_key)
            .map(|driven| &driven.feed)
    }

    /// The committed assertions, in first-commit order.
    #[must_use]
    pub fn assertions(&self) -> &[query::StoredAssertion] {
        &self.assertions
    }

    /// The committed set as a query snapshot — the snapshot the next
    /// commit's feeds will diff against until it lands.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot::new(self.assertions.clone())
    }

    /// Applies one store commit — `removed` assertions leave the
    /// committed set, `added` assertions enter it (replacing any
    /// assertion already holding their slot) — then refreshes every
    /// registered feed against the committed snapshot on `host`.
    ///
    /// Returns one result per registered feed, in registration order.
    /// The commit stands even when some results are errors; see the
    /// type docs for the failure semantics.
    pub fn commit(
        &mut self,
        host: &mut LiveSubHost,
        added: Vec<query::StoredAssertion>,
        removed: &[query::StoredAssertion],
    ) -> Vec<Result<FeedOutcome, FeedError>> {
        if !removed.is_empty() {
            let removed: BTreeSet<_> = removed.iter().map(assertion_identity).collect();
            self.assertions
                .retain(|assertion| !removed.contains(&assertion_identity(assertion)));
        }
        for assertion in added {
            let identity = assertion_identity(&assertion);
            if let Some(slot) = self
                .assertions
                .iter_mut()
                .find(|stored| assertion_identity(stored) == identity)
            {
                *slot = assertion;
            } else {
                self.assertions.push(assertion);
            }
        }
        let snapshot = self.snapshot();
        self.feeds
            .iter_mut()
            .map(|driven| {
                driven
                    .feed
                    .refresh(&snapshot, &*driven.policy, &driven.profile, host)
            })
            .collect()
    }

    /// Refreshes every feed against the committed set as it stands —
    /// a commit with an empty batch, for when only the feeds' policies
    /// changed (an authority generation moved, a graph became readable
    /// or unreadable) and the views must catch up.
    pub fn refresh_all(&mut self, host: &mut LiveSubHost) -> Vec<Result<FeedOutcome, FeedError>> {
        self.commit(host, Vec::new(), &[])
    }
}

impl Default for FeedDriver {
    fn default() -> Self {
        Self::new()
    }
}

struct SyncDrivenFeed {
    feed: QueryFeed,
    policy: Box<dyn GraphReadPolicySync>,
    profile: Profile,
}

/// Thread-safe, snapshot-free feed driver (`Send + Sync`) backed by [`TriplePatternSource`].
pub struct SyncFeedDriver {
    feeds: Vec<SyncDrivenFeed>,
}

impl fmt::Debug for SyncFeedDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncFeedDriver")
            .field("feed_count", &self.feeds.len())
            .finish()
    }
}

impl SyncFeedDriver {
    /// Empty snapshot-free feed driver.
    #[must_use]
    pub const fn new() -> Self {
        Self { feeds: Vec::new() }
    }
    /// Registers `feed` under `policy` and `profile` (updating existing `vis_key`).
    pub fn register(
        &mut self,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicySync>,
        profile: Profile,
    ) -> VisKey {
        let vis_key = feed.vis_key();
        if let Some(d) = self.feeds.iter_mut().find(|d| d.feed.vis_key() == vis_key) {
            d.policy = policy;
            d.profile = profile;
        } else {
            self.feeds.push(SyncDrivenFeed {
                feed,
                policy,
                profile,
            });
        }
        vis_key
    }
    /// Unregisters `vis_key`. Returns `true` if removed. Callers sharing a
    /// [`LiveSubHost`] must also call [`LiveSubHost::clear_view`] to drop
    /// materialized rows and history for `vis_key`.
    pub fn unregister(&mut self, vis_key: &VisKey) -> bool {
        let n = self.feeds.len();
        self.feeds.retain(|d| d.feed.vis_key() != *vis_key);
        self.feeds.len() != n
    }
    /// Returns the registered feed for `vis_key`.
    #[must_use]
    pub fn feed(&self, vis_key: &VisKey) -> Option<&QueryFeed> {
        self.feeds
            .iter()
            .find(|d| d.feed.vis_key() == *vis_key)
            .map(|d| &d.feed)
    }
    /// Number of registered feeds.
    #[must_use]
    pub const fn feed_count(&self) -> usize {
        self.feeds.len()
    }
    /// Registers `feed` (or refreshes an existing `vis_key`) against `source`.
    /// Fails closed without mutating existing feed state or `host` if an
    /// existing `vis_key` has a wider `max_rows` cap than `feed.max_rows()`,
    /// if the refresh fails, or if the optional `registration` would be refused.
    ///
    /// # Errors
    ///
    /// [`FeedError`] if validation, evaluation, or host commit fails.
    pub fn register_and_refresh(
        &mut self,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicySync>,
        profile: Profile,
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Result<(VisKey, bool, FeedOutcome), FeedError> {
        self.register_and_refresh_checked(feed, policy, profile, source, host, None)
    }

    /// Like [`Self::register_and_refresh`], also validating an incoming wire
    /// [`live_sub::Registration`] against the candidate post-refresh view state
    /// before mutating any feed or host state.
    ///
    /// # Errors
    ///
    /// [`FeedError`] if `registration` would be refused, `feed.max_rows()` is
    /// smaller than an existing feed's cap, evaluation fails, or the host commit fails.
    pub fn register_and_refresh_checked(
        &mut self,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicySync>,
        profile: Profile,
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
        registration: Option<&live_sub::Registration>,
    ) -> Result<(VisKey, bool, FeedOutcome), FeedError> {
        if let Some(reg) = registration
            && reg.page_rows == 0
        {
            return Err(FeedError::Host(live_sub::SubError::EmptyPage));
        }
        let vis_key = feed.vis_key();
        let incoming_max_rows = feed.max_rows();
        if let Some(d) = self.feeds.iter_mut().find(|d| d.feed.vis_key() == vis_key) {
            if incoming_max_rows < d.feed.max_rows() {
                return Err(FeedError::TooManyRows {
                    limit: incoming_max_rows,
                });
            }
            let (generation, initial_seed) =
                (policy.authority_generation(), d.feed.authority.is_none());
            let policy_reset = d.feed.authority.is_some_and(|prev| prev != generation);
            let next = evaluate_source(&d.feed.query, source, &*policy, &profile, d.feed.max_rows)?;
            let changes = diff(&d.feed.rows, &next);
            if let Some(reg) = registration {
                host.preview_register(reg, generation, &changes, initial_seed, policy_reset)?;
            }
            let old_policy = std::mem::replace(&mut d.policy, policy);
            let old_profile = std::mem::replace(&mut d.profile, profile);
            match d.feed.commit_evaluated_rows(
                next,
                changes,
                generation,
                initial_seed,
                policy_reset,
                host,
            ) {
                Ok(outcome) => Ok((vis_key, true, outcome)),
                Err(err) => {
                    d.policy = old_policy;
                    d.profile = old_profile;
                    Err(err)
                }
            }
        } else {
            let (generation, initial_seed) =
                (policy.authority_generation(), feed.authority.is_none());
            let policy_reset = feed.authority.is_some_and(|prev| prev != generation);
            let next = evaluate_source(&feed.query, source, &*policy, &profile, feed.max_rows)?;
            let changes = diff(&feed.rows, &next);
            if let Some(reg) = registration {
                host.preview_register(reg, generation, &changes, initial_seed, policy_reset)?;
            }
            self.feeds.push(SyncDrivenFeed {
                feed,
                policy,
                profile,
            });
            let res = if let Some(d) = self.feeds.last_mut() {
                d.feed.commit_evaluated_rows(
                    next,
                    changes,
                    generation,
                    initial_seed,
                    policy_reset,
                    host,
                )
            } else {
                return Err(FeedError::Host(live_sub::SubError::UnknownSub(0)));
            };
            match res {
                Ok(outcome) => Ok((vis_key, false, outcome)),
                Err(err) => {
                    self.feeds.pop();
                    Err(err)
                }
            }
        }
    }
    /// Drives all registered feeds from `(added, removed)` deltas + post-commit `source`,
    /// returning each feed's [`VisKey`] alongside its outcome for selective pumping.
    pub fn commit_deltas_keyed(
        &mut self,
        added: &[query::StoredAssertion],
        removed: &[query::StoredAssertion],
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Vec<(VisKey, Result<FeedOutcome, FeedError>)> {
        self.feeds
            .iter_mut()
            .map(|d| {
                (
                    d.feed.vis_key(),
                    d.feed
                        .refresh_delta_batch(added, removed, source, &*d.policy, &d.profile, host),
                )
            })
            .collect()
    }
    /// Drives all registered feeds from `(added, removed)` deltas + post-commit `source`.
    pub fn commit_deltas(
        &mut self,
        added: &[query::StoredAssertion],
        removed: &[query::StoredAssertion],
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Vec<Result<FeedOutcome, FeedError>> {
        self.commit_deltas_keyed(added, removed, source, host)
            .into_iter()
            .map(|(_, r)| r)
            .collect()
    }
    /// Refreshes one feed against `source`.
    pub fn refresh_one(
        &mut self,
        vis_key: &VisKey,
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Option<Result<FeedOutcome, FeedError>> {
        let d = self
            .feeds
            .iter_mut()
            .find(|d| d.feed.vis_key() == *vis_key)?;
        Some(
            d.feed
                .refresh_with_source(source, &*d.policy, &d.profile, host),
        )
    }
    /// Refreshes all feeds against `source`, returning each feed's [`VisKey`] alongside its outcome.
    pub fn refresh_all_keyed(
        &mut self,
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Vec<(VisKey, Result<FeedOutcome, FeedError>)> {
        self.feeds
            .iter_mut()
            .map(|d| {
                (
                    d.feed.vis_key(),
                    d.feed
                        .refresh_with_source(source, &*d.policy, &d.profile, host),
                )
            })
            .collect()
    }
    /// Refreshes all feeds against `source`.
    pub fn refresh_all(
        &mut self,
        source: &dyn TriplePatternSource,
        host: &mut LiveSubHost,
    ) -> Vec<Result<FeedOutcome, FeedError>> {
        self.refresh_all_keyed(source, host)
            .into_iter()
            .map(|(_, r)| r)
            .collect()
    }
}

impl Default for SyncFeedDriver {
    fn default() -> Self {
        Self::new()
    }
}

fn previous_supports_are_duplicated(assertions: &[query::StoredAssertion]) -> bool {
    let mut seen = BTreeSet::new();
    assertions
        .iter()
        .any(|assertion| !seen.insert(assertion_support(assertion)))
}

/// Apply one-pattern assertion deltas to the materialized result.
fn evaluate_single_pattern_delta(
    query: &Query,
    current: &Rows,
    previous: &[query::StoredAssertion],
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let (added, removed) = snapshot.changed_assertions(previous);
    if added.is_empty() && removed.is_empty() {
        return Ok(current.clone());
    }

    // Keep polarity separate: a support's public identity is only its digest
    // and assertion index, while snapshot identity also includes its hash
    // profile and graph. A support can therefore leave one row and appear in
    // another during the same refresh.
    let added_rows = if added.is_empty() {
        Rows::new()
    } else {
        evaluate(query, &Snapshot::new(added), policy, profile, usize::MAX)?
    };
    let removed_rows = if removed.is_empty() {
        Rows::new()
    } else {
        evaluate(query, &Snapshot::new(removed), policy, profile, usize::MAX)?
    };
    let mut next = current.clone();
    for (key, supports) in removed_rows {
        let empty = if let Some(current_supports) = next.get_mut(&key) {
            for support in supports {
                current_supports.remove(&support);
            }
            current_supports.is_empty()
        } else {
            false
        };
        if empty {
            next.remove(&key);
        }
    }
    for (key, supports) in added_rows {
        next.entry(key).or_default().extend(supports);
    }

    let row_count = next.values().fold(0usize, |total, supports| {
        total.saturating_add(supports.len())
    });
    if row_count > max_rows {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

/// Re-evaluate only join matches touched by assertions changed in this
/// snapshot, then merge those matches into the materialized result.
fn evaluate_multi_pattern_delta(
    query: &Query,
    current: &Rows,
    previous: &[query::StoredAssertion],
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let (added, removed) = snapshot.changed_assertions(previous);
    if added.is_empty() && removed.is_empty() {
        return Ok(current.clone());
    }

    let previous_snapshot = Snapshot::new(previous.to_vec());
    let mut next = current.clone();
    for assertion in removed {
        let affected =
            evaluate_assertion_joins(query, &previous_snapshot, &assertion, policy, profile)?;
        remove_rows(&mut next, affected);
    }
    for assertion in added {
        let affected = evaluate_assertion_joins(query, snapshot, &assertion, policy, profile)?;
        add_rows(&mut next, affected);
    }

    let support_count = next.values().fold(0usize, |total, supports| {
        total.saturating_add(supports.len())
    });
    if support_count > max_rows {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

/// Find matches containing one changed assertion at a chosen pattern
/// position. The query runner seeds bindings from the assertion, restricts
/// that position by identity, and indexes earlier patterns by the bindings.
fn evaluate_assertion_joins(
    query: &Query,
    snapshot: &Snapshot,
    assertion: &query::StoredAssertion,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<Rows, FeedError> {
    let mut rows = Rows::new();
    for position in 0..query.patterns.len() {
        let mut paged = query.clone();
        paged.limit = Some(profile.row_ceiling);
        paged.cursor = None;

        loop {
            let page =
                query::run_with_assertion(&paged, snapshot, policy, profile, position, assertion)?;
            for row in page.rows {
                let Some(matched) = row.matched.get(position) else {
                    continue;
                };
                if matched.record != assertion.record || matched.index != assertion.index {
                    continue;
                }
                rows.entry(row_key(&row.values)?)
                    .or_default()
                    .insert(support_of(&row.matched));
            }
            match page.next_cursor {
                Some(next) if !page.complete => paged.cursor = Some(next),
                _ => break,
            }
        }
    }
    Ok(rows)
}

fn remove_rows(current: &mut Rows, removed: Rows) {
    for (key, supports) in removed {
        let empty = if let Some(current_supports) = current.get_mut(&key) {
            for support in supports {
                current_supports.remove(&support);
            }
            current_supports.is_empty()
        } else {
            false
        };
        if empty {
            current.remove(&key);
        }
    }
}

fn add_rows(current: &mut Rows, added: Rows) {
    for (key, supports) in added {
        current.entry(key).or_default().extend(supports);
    }
}

fn assertion_support(assertion: &query::StoredAssertion) -> Support {
    support_of(&[Matched {
        record: assertion.record,
        index: assertion.index,
        source_record: assertion.source_record,
    }])
}

/// Evaluate `query` to completion, collecting each row's supports.
fn evaluate(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let mut paged = query.clone();
    paged.limit = Some(profile.row_ceiling);
    paged.cursor = None;
    let mut rows = Rows::new();
    let mut seen = 0usize;
    loop {
        let page = query::run(&paged, snapshot, policy, profile)?;
        seen = seen.saturating_add(page.rows.len());
        if seen > max_rows {
            return Err(FeedError::TooManyRows { limit: max_rows });
        }
        for row in page.rows {
            rows.entry(row_key(&row.values)?)
                .or_default()
                .insert(support_of(&row.matched));
        }
        match page.next_cursor {
            Some(next) if !page.complete => paged.cursor = Some(next),
            _ => return Ok(rows),
        }
    }
}

fn evaluate_source(
    query: &Query,
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let mut paged = query.clone();
    paged.limit = Some(profile.row_ceiling);
    paged.cursor = None;
    let (mut rows, mut seen) = (Rows::new(), 0usize);
    loop {
        let page = query::run_with_source(&paged, source, policy, profile)?;
        seen = seen.saturating_add(page.rows.len());
        if seen > max_rows {
            return Err(FeedError::TooManyRows { limit: max_rows });
        }
        for row in page.rows {
            rows.entry(row_key(&row.values)?)
                .or_default()
                .insert(support_of(&row.matched));
        }
        match page.next_cursor {
            Some(next) if !page.complete => paged.cursor = Some(next),
            _ => return Ok(rows),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_single_pattern_delta_source(
    query: &Query,
    current: &Rows,
    added: &[query::StoredAssertion],
    removed: &[query::StoredAssertion],
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    let added_rows = if added.is_empty() {
        Rows::new()
    } else {
        evaluate(
            query,
            &Snapshot::new(added.to_vec()),
            policy,
            profile,
            usize::MAX,
        )?
    };
    let removed_rows = if removed.is_empty() {
        Rows::new()
    } else {
        evaluate(
            query,
            &Snapshot::new(removed.to_vec()),
            policy,
            profile,
            usize::MAX,
        )?
    };
    let mut next = current.clone();
    let readable = if removed_rows.is_empty() {
        Vec::new()
    } else {
        source.readable_graphs(policy)?
    };
    for (key, supports) in removed_rows {
        if let Some(cur) = next.get_mut(&key) {
            for s in supports {
                if !support_still_matches_in_source(query, &key, s, &readable, source, policy)? {
                    cur.remove(&s);
                }
            }
            if cur.is_empty() {
                next.remove(&key);
            }
        }
    }
    for (key, supports) in added_rows {
        next.entry(key).or_default().extend(supports);
    }
    if next
        .values()
        .fold(0usize, |acc, s| acc.saturating_add(s.len()))
        > max_rows
    {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

fn delta_has_collision(
    added: &[query::StoredAssertion],
    removed: &[query::StoredAssertion],
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
) -> Result<bool, FeedError> {
    let mut seen_added = BTreeSet::new();
    for a in added {
        if !policy.may_read(&a.graph) {
            continue;
        }
        let aref = a.assertion_ref();
        if !seen_added.insert(aref) {
            return Ok(true);
        }
        let live = source.lookup_assertions(&aref, policy)?;
        if live.len() > 1 || live.iter().any(|existing| existing.triple != a.triple) {
            return Ok(true);
        }
    }
    let mut seen_removed = BTreeSet::new();
    for a in removed {
        if !policy.may_read(&a.graph) {
            continue;
        }
        let aref = a.assertion_ref();
        if seen_added.contains(&aref) || !seen_removed.insert(aref) {
            return Ok(true);
        }
        if !source.lookup_assertions(&aref, policy)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn support_still_matches_in_source(
    query: &Query,
    target_key: &[u8],
    support: Support,
    readable: &[[u8; 32]],
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
) -> Result<bool, FeedError> {
    let Some(pat) = query.patterns.first() else {
        return Ok(false);
    };
    let graphs: Vec<[u8; 32]> = match pat.graph {
        Some(g) => {
            if policy.may_read(&g) {
                vec![*g.as_bytes()]
            } else {
                Vec::new()
            }
        }
        None => readable.to_vec(),
    };
    for graph in graphs {
        for hp in HashProfile::ALL {
            let aref = AssertionRef {
                graph,
                tag: hp.tag(),
                digest: support.envelope,
                index: support.index,
            };
            for a in source.lookup_assertions(&aref, policy)? {
                let mut b = BTreeMap::new();
                if query::assertion_matches_pattern(pat, &a, &mut b)
                    && row_key(
                        &query
                            .projection
                            .iter()
                            .map(|v| b[v].clone())
                            .collect::<Vec<_>>(),
                    )? == target_key
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn removed_support_may_survive(
    added: &[query::StoredAssertion],
    removed: &[query::StoredAssertion],
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
) -> Result<bool, FeedError> {
    if removed.is_empty() {
        return Ok(false);
    }
    let added_supports: BTreeSet<([u8; 32], u32)> = added
        .iter()
        .map(|a| (*a.record.content_id().digest(), a.index))
        .collect();
    let readable = source.readable_graphs(policy)?;
    for a in removed {
        let digest = *a.record.content_id().digest();
        let index = a.index;
        if added_supports.contains(&(digest, index)) {
            return Ok(true);
        }
        for &graph in &readable {
            for hp in HashProfile::ALL {
                let aref = AssertionRef {
                    graph,
                    tag: hp.tag(),
                    digest,
                    index,
                };
                if source.lookup_assertion(&aref, policy)?.is_some() {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_multi_pattern_delta_source(
    query: &Query,
    current: &Rows,
    added: &[query::StoredAssertion],
    removed: &[query::StoredAssertion],
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<Rows, FeedError> {
    if removed_support_may_survive(added, removed, source, policy)? {
        return evaluate_source(query, source, policy, profile, max_rows);
    }
    let mut next = current.clone();
    if !removed.is_empty() {
        let overlay = OverlaySource::new(source, added, removed);
        for a in removed {
            remove_rows(
                &mut next,
                evaluate_assertion_joins_source(query, &overlay, a, policy, profile)?,
            );
        }
    }
    for a in added {
        add_rows(
            &mut next,
            evaluate_assertion_joins_source(query, source, a, policy, profile)?,
        );
    }
    if next
        .values()
        .fold(0usize, |acc, s| acc.saturating_add(s.len()))
        > max_rows
    {
        return Err(FeedError::TooManyRows { limit: max_rows });
    }
    Ok(next)
}

fn evaluate_assertion_joins_source(
    query: &Query,
    source: &dyn TriplePatternSource,
    assertion: &query::StoredAssertion,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<Rows, FeedError> {
    let mut rows = Rows::new();
    for pos in 0..query.patterns.len() {
        let (mut paged, mut cur) = (query.clone(), None);
        paged.limit = Some(profile.row_ceiling);
        loop {
            paged.cursor = cur;
            let page =
                query::run_with_assertion_source(&paged, source, policy, profile, pos, assertion)?;
            for row in page.rows {
                if row
                    .matched
                    .get(pos)
                    .is_some_and(|m| m.record == assertion.record && m.index == assertion.index)
                {
                    rows.entry(row_key(&row.values)?)
                        .or_default()
                        .insert(support_of(&row.matched));
                }
            }
            match page.next_cursor {
                Some(next) if !page.complete => cur = Some(next),
                _ => break,
            }
        }
    }
    Ok(rows)
}

struct OverlaySource<'a> {
    base: &'a dyn TriplePatternSource,
    exclude_refs: BTreeSet<AssertionRef>,
    extra: Snapshot,
}
impl<'a> OverlaySource<'a> {
    fn new(
        base: &'a dyn TriplePatternSource,
        added: &[query::StoredAssertion],
        removed: &[query::StoredAssertion],
    ) -> Self {
        let mut exclude_refs: BTreeSet<AssertionRef> = added
            .iter()
            .map(query::StoredAssertion::assertion_ref)
            .collect();
        exclude_refs.extend(removed.iter().map(query::StoredAssertion::assertion_ref));
        Self {
            base,
            exclude_refs,
            extra: Snapshot::new(removed.to_vec()),
        }
    }
}

fn enc_overlay_tok(phase: u8, inner: &[u8]) -> Vec<u8> {
    [&[phase][..], inner].concat()
}

impl TriplePatternSource for OverlaySource<'_> {
    fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, QueryError> {
        let mut set: BTreeSet<[u8; 32]> = self.base.readable_graphs(policy)?.into_iter().collect();
        set.extend(TriplePatternSource::readable_graphs(&self.extra, policy)?);
        Ok(set.into_iter().collect())
    }
    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, QueryError> {
        self.base.visible_frontier(policy)
    }
    fn scan_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, QueryError> {
        if limit == 0 {
            return Err(QueryError::InvalidPattern("limit must be at least 1"));
        }
        let (phase, inner) = match after {
            Some(b) => {
                let (&p, rest) = b.split_first().ok_or(QueryError::CursorMismatch)?;
                if p > 1 {
                    return Err(QueryError::CursorMismatch);
                }
                (p, if rest.is_empty() { None } else { Some(rest) })
            }
            None => (0, None),
        };
        let (mut rows, mut scanned_steps) = (Vec::new(), 0_u64);
        if phase == 0 {
            let mut base_after = inner.map(<[u8]>::to_vec);
            loop {
                let bp = self.base.scan_pattern(
                    pattern,
                    policy,
                    base_after.as_deref(),
                    limit.saturating_sub(rows.len()).max(1),
                )?;
                scanned_steps = scanned_steps.saturating_add(bp.scanned_steps);
                for r in bp.rows {
                    if !self.exclude_refs.contains(&r.assertion_ref()) {
                        rows.push(r);
                    }
                }
                if rows.len() == limit {
                    let next = match bp.next_after {
                        Some(t) => Some(enc_overlay_tok(0, &t)),
                        None => (!self
                            .extra
                            .scan_pattern(pattern, policy, None, 1)?
                            .rows
                            .is_empty())
                        .then(|| enc_overlay_tok(1, &[])),
                    };
                    return Ok(PatternScanPage {
                        rows,
                        next_after: next,
                        scanned_steps,
                    });
                }
                match bp.next_after {
                    Some(t) => base_after = Some(t),
                    None => break,
                }
            }
            let rem = limit.saturating_sub(rows.len());
            if rem > 0 && !self.extra.is_empty() {
                let ep = self.extra.scan_pattern(pattern, policy, None, rem)?;
                rows.extend(ep.rows);
                return Ok(PatternScanPage {
                    rows,
                    next_after: ep.next_after.map(|t| enc_overlay_tok(1, &t)),
                    scanned_steps: scanned_steps.saturating_add(ep.scanned_steps),
                });
            }
            return Ok(PatternScanPage {
                rows,
                next_after: None,
                scanned_steps,
            });
        }
        let ep = self.extra.scan_pattern(pattern, policy, inner, limit)?;
        Ok(PatternScanPage {
            rows: ep.rows,
            next_after: ep.next_after.map(|t| enc_overlay_tok(1, &t)),
            scanned_steps: ep.scanned_steps,
        })
    }
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Option<query::StoredAssertion>, QueryError> {
        if let Some(found) = self.extra.lookup_assertion(id, policy)? {
            return Ok(Some(found));
        }
        if self.exclude_refs.contains(id) {
            return Ok(None);
        }
        self.base.lookup_assertion(id, policy)
    }
    fn lookup_assertions(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<query::StoredAssertion>, QueryError> {
        let mut out = self.extra.lookup_assertions(id, policy)?;
        if !self.exclude_refs.contains(id) {
            out.extend(self.base.lookup_assertions(id, policy)?);
        }
        Ok(out)
    }
    fn resume_token(
        &self,
        a: &query::StoredAssertion,
        pat: &ByteTriplePattern<'_>,
        inc: bool,
    ) -> Result<Option<Vec<u8>>, QueryError> {
        if let Some(tok) = self.extra.resume_token(a, pat, inc)? {
            return Ok(Some(enc_overlay_tok(1, &tok)));
        }
        if self.exclude_refs.contains(&a.assertion_ref()) {
            return Ok(None);
        }
        Ok(self
            .base
            .resume_token(a, pat, inc)?
            .map(|tok| enc_overlay_tok(0, &tok)))
    }
}

/// The changes that turn `old` into `new`: withdrawals first, then
/// assertions, each in key and support order.
fn diff(old: &Rows, new: &Rows) -> Vec<Change> {
    let empty = BTreeSet::new();
    let mut withdrawals = Vec::new();
    for (key, supports) in old {
        let kept = new.get(key).unwrap_or(&empty);
        for support in supports.difference(kept) {
            withdrawals.push(Change::Withdraw {
                key: key.clone(),
                support: *support,
            });
        }
    }
    let mut assertions = Vec::new();
    for (key, supports) in new {
        let had = old.get(key).unwrap_or(&empty);
        for support in supports.difference(had) {
            assertions.push(Change::Assert {
                key: key.clone(),
                value: Vec::new(),
                support: *support,
            });
        }
    }
    withdrawals.extend(assertions);
    withdrawals
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use crate::graph::live_sub::{HostConfig, LiveSubHost};
    use crate::graph::query::{
        DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
        TriplePattern, Variable,
    };
    use crate::graph::term::{Term, Triple};
    use crate::id_shape::{ContentId, HashProfile};
    use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

    use super::QueryFeed;

    fn term(s: &str) -> Term {
        Term::typed(1, s.as_bytes().to_vec())
    }
    fn assertion(g: u8, rec: u8, s: &str, p: &str, o: &str) -> StoredAssertion {
        StoredAssertion {
            record: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [rec; 32],
            )),
            index: 0,
            graph: LogicalGraphId::new([g; 32]),
            triple: Triple::new(term(s), term(p), term(o)),
            source_record: None,
        }
    }
    struct Pol(BTreeSet<[u8; 32]>);
    impl GraphReadPolicy for Pol {
        fn may_read(&self, g: &LogicalGraphId) -> bool {
            self.0.contains(g.as_bytes())
        }
        fn authority_generation(&self) -> u64 {
            1
        }
        fn disclosure_profile(&self) -> DisclosureProfile {
            DisclosureProfile::LowDisclosure
        }
    }

    /// Regression test (Wave 1 Challenger 2 FAIL-1): `OverlaySource` pagination with
    /// `row_ceiling=1` must retract `e_rem` and `n_rem` without leaking dead join row ("a", "a").
    #[test]
    fn refresh_delta_batch_overlay_pagination_retracts_cleanly() {
        let g1 = LogicalGraphId::new([1u8; 32]);
        let (x, y, z) = (
            Variable::new("x").unwrap(),
            Variable::new("y").unwrap(),
            Variable::new("z").unwrap(),
        );
        let query = Query {
            patterns: vec![
                TriplePattern {
                    graph: Some(g1),
                    subject: Some(TermPattern::Var(x.clone())),
                    predicate: Some(TermPattern::Exact(term("edge"))),
                    object: Some(TermPattern::Var(y.clone())),
                },
                TriplePattern {
                    graph: Some(g1),
                    subject: Some(TermPattern::Var(y)),
                    predicate: Some(TermPattern::Exact(term("next"))),
                    object: Some(TermPattern::Var(z.clone())),
                },
            ],
            projection: vec![x, z],
            limit: None,
            cursor: None,
        };
        let e_rem = assertion(1, 1, "a", "edge", "hub");
        let n_rem = assertion(1, 2, "hub", "next", "a");
        let e_keep = assertion(1, 3, "z", "edge", "hub");
        let n_keep = assertion(1, 4, "hub", "next", "z");
        let pre = Snapshot::new(vec![
            e_rem.clone(),
            n_rem.clone(),
            e_keep.clone(),
            n_keep.clone(),
        ]);
        let post = Snapshot::new(vec![e_keep, n_keep]);
        let pol = Pol(BTreeSet::from([[1u8; 32]]));
        let tiny = Profile {
            page_default: 1,
            row_ceiling: 1,
            max_steps: 10_000,
        };
        let mut host = LiveSubHost::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let mut feed = QueryFeed::new(&[9u8; 32], query, 100);
        feed.refresh_with_source(&pre, &pol, &tiny, &mut host)
            .unwrap();
        assert_eq!(feed.rows().len(), 4);
        feed.refresh_delta_batch(&[], &[e_rem, n_rem], &post, &pol, &tiny, &mut host)
            .unwrap();
        let rows = feed.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            super::decode_row_key(&rows[0].0).unwrap(),
            vec![term("z"), term("z")]
        );
    }

    /// Regression test (Wave 1 Challenger 2 FAIL-2): Retracting g1 copies of shared
    /// cross-graph (record.digest, index) must preserve still-valid g2 join match.
    #[test]
    fn refresh_delta_batch_preserves_duplicate_cross_graph_support() {
        let (x, y, z) = (
            Variable::new("x").unwrap(),
            Variable::new("y").unwrap(),
            Variable::new("z").unwrap(),
        );
        let query = Query {
            patterns: vec![
                TriplePattern {
                    graph: None,
                    subject: Some(TermPattern::Var(x.clone())),
                    predicate: Some(TermPattern::Exact(term("edge"))),
                    object: Some(TermPattern::Var(y.clone())),
                },
                TriplePattern {
                    graph: None,
                    subject: Some(TermPattern::Var(y)),
                    predicate: Some(TermPattern::Exact(term("next"))),
                    object: Some(TermPattern::Var(z.clone())),
                },
            ],
            projection: vec![x, z],
            limit: None,
            cursor: None,
        };
        let g1_e = assertion(1, 10, "m", "edge", "hub");
        let g1_n = assertion(1, 11, "hub", "next", "val");
        let g2_e = assertion(2, 10, "m", "edge", "hub");
        let g2_n = assertion(2, 11, "hub", "next", "val");
        let pre = Snapshot::new(vec![g1_e.clone(), g1_n.clone(), g2_e.clone(), g2_n.clone()]);
        let post = Snapshot::new(vec![g2_e, g2_n]);
        let pol = Pol(BTreeSet::from([[1u8; 32], [2u8; 32]]));
        let mut host = LiveSubHost::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let mut feed = QueryFeed::new(&[9u8; 32], query, 100);
        feed.refresh_with_source(&pre, &pol, &Profile::INITIAL, &mut host)
            .unwrap();
        assert_eq!(feed.rows().len(), 1);
        feed.refresh_delta_batch(
            &[],
            &[g1_e, g1_n],
            &post,
            &pol,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
        assert_eq!(feed.rows().len(), 1);
    }

    struct MultiSource(Vec<StoredAssertion>);
    impl crate::graph::query::TriplePatternSource for MultiSource {
        fn readable_graphs(
            &self,
            policy: &dyn GraphReadPolicy,
        ) -> Result<Vec<[u8; 32]>, crate::graph::query::QueryError> {
            let mut g = BTreeSet::new();
            for a in &self.0 {
                if policy.may_read(&a.graph) {
                    g.insert(*a.graph.as_bytes());
                }
            }
            Ok(g.into_iter().collect())
        }
        fn visible_frontier(
            &self,
            policy: &dyn GraphReadPolicy,
        ) -> Result<crate::graph::cursor::Frontier, crate::graph::query::QueryError> {
            let _ = policy;
            Ok(crate::graph::cursor::Frontier([0u8; 32]))
        }
        fn scan_pattern(
            &self,
            pat: &crate::graph::query::ByteTriplePattern<'_>,
            policy: &dyn GraphReadPolicy,
            after: Option<&[u8]>,
            limit: usize,
        ) -> Result<crate::graph::query::PatternScanPage, crate::graph::query::QueryError> {
            let start = after.map_or(0usize, |b| usize::from_be_bytes(b.try_into().unwrap()));
            let mut rows = Vec::new();
            let mut idx = start;
            let mut steps = 0u64;
            while idx < self.0.len() && rows.len() < limit {
                steps += 1;
                let a = &self.0[idx];
                idx += 1;
                if !policy.may_read(&a.graph) {
                    continue;
                }
                if let Some(g) = pat.graph
                    && *a.graph.as_bytes() != g
                {
                    continue;
                }
                if let Some(s) = pat.subject
                    && a.triple.subject.to_bytes().unwrap() != s
                {
                    continue;
                }
                if let Some(p) = pat.predicate
                    && a.triple.predicate.to_bytes().unwrap() != p
                {
                    continue;
                }
                if let Some(o) = pat.object
                    && a.triple.object.to_bytes().unwrap() != o
                {
                    continue;
                }
                rows.push(a.clone());
            }
            let next_after = (idx < self.0.len()).then(|| idx.to_be_bytes().to_vec());
            Ok(crate::graph::query::PatternScanPage {
                rows,
                next_after,
                scanned_steps: steps,
            })
        }
        fn lookup_assertion(
            &self,
            id: &crate::graph::cursor::AssertionRef,
            policy: &dyn GraphReadPolicy,
        ) -> Result<Option<StoredAssertion>, crate::graph::query::QueryError> {
            Ok(self.lookup_assertions(id, policy)?.into_iter().next())
        }
        fn lookup_assertions(
            &self,
            id: &crate::graph::cursor::AssertionRef,
            policy: &dyn GraphReadPolicy,
        ) -> Result<Vec<StoredAssertion>, crate::graph::query::QueryError> {
            if !policy.may_read(&LogicalGraphId::new(id.graph)) {
                return Ok(Vec::new());
            }
            Ok(self
                .0
                .iter()
                .filter(|a| a.assertion_ref() == *id)
                .cloned()
                .collect())
        }
        fn resume_token(
            &self,
            a: &StoredAssertion,
            _pat: &crate::graph::query::ByteTriplePattern<'_>,
            inc: bool,
        ) -> Result<Option<Vec<u8>>, crate::graph::query::QueryError> {
            let pos = self
                .0
                .iter()
                .position(|x| x == a)
                .map(|i| if inc { i } else { i + 1 });
            Ok(pos.map(|p| p.to_be_bytes().to_vec()))
        }
    }

    /// Regression test (Wave 2 C1 W2-FAIL 1..4 / C2 W2-FAIL-1..4): colliding
    /// `(graph, record, index)` assertions in single-pattern add/retract,
    /// multi-pattern retract, cross-batch add+retract, and cross-graph support.
    #[test]
    fn refresh_delta_batch_colliding_refs_and_cross_graph_support() {
        let g1 = LogicalGraphId::new([1u8; 32]);
        let (x, y, z) = (
            Variable::new("x").unwrap(),
            Variable::new("y").unwrap(),
            Variable::new("z").unwrap(),
        );
        let pol = Pol(BTreeSet::from([[1u8; 32], [2u8; 32]]));
        let mut host = LiveSubHost::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });

        // Multi-pattern colliding retract (W2-FAIL 1).
        let q2 = Query {
            patterns: vec![
                TriplePattern {
                    graph: Some(g1),
                    subject: Some(TermPattern::Var(x.clone())),
                    predicate: Some(TermPattern::Exact(term("edge"))),
                    object: Some(TermPattern::Var(y.clone())),
                },
                TriplePattern {
                    graph: Some(g1),
                    subject: Some(TermPattern::Var(y)),
                    predicate: Some(TermPattern::Exact(term("next"))),
                    object: Some(TermPattern::Var(z.clone())),
                },
            ],
            projection: vec![x.clone(), z],
            limit: None,
            cursor: None,
        };
        let a1 = assertion(1, 5, "a", "edge", "hub");
        let a2 = assertion(1, 5, "b", "edge", "hub");
        let next = assertion(1, 6, "hub", "next", "z");
        let mut f2 = QueryFeed::new(&[1u8; 32], q2.clone(), 100);
        let init = f2
            .refresh_with_source(
                &MultiSource(vec![a1.clone(), a2.clone(), next.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host,
            )
            .unwrap();
        assert_eq!(init.asserted, 2);
        let ret = f2
            .refresh_delta_batch(
                &[],
                &[a1.clone(), a2.clone()],
                &MultiSource(vec![next.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host,
            )
            .unwrap();
        assert_eq!(ret.withdrawn, 2);
        assert_eq!(f2.rows(), [] as [(std::vec::Vec<u8>, usize); 0]);

        // Cross-batch colliding add + other retract (W2-FAIL 3).
        let mut f3 = QueryFeed::new(&[2u8; 32], q2, 100);
        assert_eq!(
            f3.refresh_with_source(
                &MultiSource(vec![a1.clone(), next.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host
            )
            .unwrap()
            .asserted,
            1
        );
        let cross = f3
            .refresh_delta_batch(
                &[a2.clone()],
                &[next],
                &MultiSource(vec![a1.clone(), a2.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host,
            )
            .unwrap();
        assert_eq!(cross.withdrawn, 1);
        assert_eq!(f3.rows(), [] as [(std::vec::Vec<u8>, usize); 0]);

        // Single-pattern colliding add and retract (W2-FAIL 2).
        let q1 = Query {
            patterns: vec![TriplePattern {
                graph: Some(g1),
                subject: Some(TermPattern::Var(x.clone())),
                predicate: Some(TermPattern::Exact(term("edge"))),
                object: Some(TermPattern::Exact(term("hub"))),
            }],
            projection: vec![x.clone()],
            limit: None,
            cursor: None,
        };
        let mut f1 = QueryFeed::new(&[3u8; 32], q1, 100);
        f1.refresh_with_source(&MultiSource(vec![]), &pol, &Profile::INITIAL, &mut host)
            .unwrap();
        let added = f1
            .refresh_delta_batch(
                &[a1.clone(), a2.clone()],
                &[],
                &MultiSource(vec![a1.clone(), a2.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host,
            )
            .unwrap();
        assert_eq!(added.asserted, 2);
        assert_eq!(f1.rows().len(), 2);
        let removed = f1
            .refresh_delta_batch(
                &[],
                &[a1, a2],
                &MultiSource(vec![]),
                &pol,
                &Profile::INITIAL,
                &mut host,
            )
            .unwrap();
        assert_eq!(removed.withdrawn, 2);
        assert_eq!(f1.rows(), [] as [(std::vec::Vec<u8>, usize); 0]);

        // Single-pattern cross-graph colliding support where non-matching sibling is returned first (W2-FAIL 4).
        let qx = Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(x.clone())),
                predicate: Some(TermPattern::Exact(term("edge"))),
                object: Some(TermPattern::Exact(term("hub"))),
            }],
            projection: vec![x],
            limit: None,
            cursor: None,
        };
        let nm = assertion(1, 5, "nm00", "OTHER", "v");
        let keep_g1 = assertion(1, 5, "z", "edge", "hub");
        let rem_g2 = assertion(2, 5, "z", "edge", "hub");
        let mut fx = QueryFeed::new(&[4u8; 32], qx, 100);
        assert_eq!(
            fx.refresh_with_source(
                &MultiSource(vec![nm.clone(), keep_g1.clone(), rem_g2.clone()]),
                &pol,
                &Profile::INITIAL,
                &mut host
            )
            .unwrap()
            .asserted,
            1
        );
        fx.refresh_delta_batch(
            &[],
            &[rem_g2],
            &MultiSource(vec![nm, keep_g1]),
            &pol,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
        assert_eq!(fx.rows().len(), 1);
    }
}
