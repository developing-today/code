//! Bounded stratified Datalog over a graph snapshot (#21524, IDEA-0570,
//! second slice; the first slice, linear transitive closure, is
//! [`super::reach`]).
//!
//! A [`Program`] is a set of [`Rule`]s over binary relations. A relation
//! is named by a predicate [`Term`]; its tuples are `(subject, object)`
//! pairs. A relation is either extensional — the assertions
//! `subject predicate object` of the snapshot, filtered by the caller's
//! read policy exactly as [`super::query`] and [`super::reach`] filter
//! them — or intensional, defined by the rules whose head names it.
//!
//! ```text
//! ancestor(X, Y) :- parent(X, Y).
//! ancestor(X, Y) :- parent(X, Z), ancestor(Z, Y).
//! rooted(X)      :- ancestor(ROOT, X), not blocked(X, X).
//! ```
//!
//! Stratification is checked before anything is evaluated. A rule may
//! negate only a relation from a strictly lower stratum, so negation is
//! always negation-as-failure over a completed relation; a program whose
//! dependency graph negates inside a cycle is refused with
//! [`DatalogError::Unstratified`] instead of being given an arbitrary
//! semantics. A positive literal may recurse inside its own stratum.
//!
//! Evaluation is bounded three ways, each an operator ceiling in
//! [`DatalogLimits`] the request cannot raise:
//!
//! - `max_strata` bounds the number of strata;
//! - `max_derived_tuples` bounds how many intensional tuples one
//!   evaluation may derive; deriving more fails with
//!   [`DatalogError::DerivedExceeded`];
//! - `max_steps` bounds candidate examinations during joins; running
//!   past it fails with [`DatalogError::BudgetExceeded`].
//!
//! Neither failure returns partial results that could look complete.
//! Rules are range-restricted: every head variable and every variable
//! of a negated literal must occur in a positive body literal, so no
//! rule can invent or universally quantify terms.
//!
//! Output order is stable: by predicate bytes, then subject bytes, then
//! object bytes. Each derived tuple names the stratum it was completed
//! in. [`compile`] lowers programs into [`CompiledProgram`] with
//! [`TriplePattern`] literals for [`evaluate_with_source`] over any
//! [`TriplePatternSource`] (such as `id_store::graph_query_ir::evaluate_datalog`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use super::cursor::Frontier;
use super::query::{
    ByteTriplePattern, Cost, GraphReadPolicy, Query, Snapshot, TermPattern, TriplePattern,
    TriplePatternSource, Variable,
};
use super::term::Term;

/// Most rules one program may carry.
pub const MAX_RULES: usize = 64;
/// Most body literals one rule may carry.
pub const MAX_BODY_LITERALS: usize = 8;

/// One argument of a literal or head: a variable or an exact term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// Binds, or must equal, this variable.
    Var(Variable),
    /// Matches exactly this term.
    Const(Term),
}

/// One body literal: `subject predicate object`, optionally negated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Literal {
    /// The relation name.
    pub predicate: Term,
    /// Subject argument.
    pub subject: Arg,
    /// Object argument.
    pub object: Arg,
    /// True for negation-as-failure over a completed lower stratum.
    pub negated: bool,
}

/// One rule: `head_subject head_predicate head_object :- body`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// The relation the rule derives.
    pub head_predicate: Term,
    /// Head subject argument (a variable bound by the body).
    pub head_subject: Arg,
    /// Head object argument (a variable bound by the body, or a term).
    pub head_object: Arg,
    /// Body literals; positive literals are joined first, negated
    /// literals are checked afterwards, whatever order they are
    /// written in.
    pub body: Vec<Literal>,
}

/// A Datalog program: a non-empty set of rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The rules, evaluated stratum by stratum.
    pub rules: Vec<Rule>,
}

/// Operator-validated ceilings. Requests cannot raise them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatalogLimits {
    /// Most strata one program may use.
    pub max_strata: u32,
    /// Most intensional tuples one evaluation may derive.
    pub max_derived_tuples: u32,
    /// Most candidate examinations one evaluation may take.
    pub max_steps: u64,
}

impl DatalogLimits {
    /// The initial deployment ceilings.
    pub const INITIAL: Self = Self {
        max_strata: 16,
        max_derived_tuples: 10_000,
        max_steps: 1_000_000,
    };
}

/// One derived intensional tuple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedTuple {
    /// The relation it belongs to.
    pub predicate: Term,
    /// Its subject.
    pub subject: Term,
    /// Its object.
    pub object: Term,
    /// The stratum the tuple's relation was completed in.
    pub stratum: u32,
}

/// The result of one evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    /// Every derived tuple, in stable order.
    pub derived: Vec<DerivedTuple>,
    /// How many strata the program used.
    pub strata: u32,
    /// The frontier of the readable subgraph it was read at.
    pub snapshot: Frontier,
    /// What it cost; `returned` counts derived tuples.
    pub cost: Cost,
}

/// Why a program was refused or an evaluation stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatalogError {
    /// The program is malformed or not range-restricted.
    InvalidProgram(&'static str),
    /// Negation occurs inside a dependency cycle.
    Unstratified,
    /// The program needs more strata than the ceiling allows.
    StrataExceeded {
        /// Strata the program needs.
        strata: u32,
    },
    /// Evaluation derived more tuples than the ceiling allows.
    DerivedExceeded {
        /// Tuples derived before stopping.
        derived: u32,
    },
    /// Evaluation ran past the step budget.
    BudgetExceeded {
        /// Steps taken before stopping.
        scanned: u64,
    },
}

impl DatalogError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::InvalidProgram(_) => "invalid_program",
            Self::Unstratified => "unstratified",
            Self::StrataExceeded { .. } => "strata_exceeded",
            Self::DerivedExceeded { .. } => "derived_exceeded",
            Self::BudgetExceeded { .. } => "budget_exceeded",
        }
    }
}

impl fmt::Display for DatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProgram(why) => write!(f, "invalid datalog program: {why}"),
            Self::Unstratified => {
                write!(f, "datalog program negates inside a dependency cycle")
            }
            Self::StrataExceeded { strata } => {
                write!(f, "datalog program needs {strata} strata, over the ceiling")
            }
            Self::DerivedExceeded { derived } => {
                write!(
                    f,
                    "datalog evaluation stopped after deriving {derived} tuples, over the ceiling"
                )
            }
            Self::BudgetExceeded { scanned } => {
                write!(
                    f,
                    "datalog evaluation stopped after {scanned} steps, over budget"
                )
            }
        }
    }
}

impl std::error::Error for DatalogError {}

fn bytes(term: &Term) -> Vec<u8> {
    term.to_bytes().unwrap_or_default()
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn checked_bytes(term: &Term) -> Result<Vec<u8>, DatalogError> {
    term.to_bytes()
        .map_err(|_| DatalogError::InvalidProgram("term exceeds maximum encoded byte length"))
}

type TupleSet = BTreeSet<(Vec<u8>, Vec<u8>)>;

/// Relations keyed by predicate bytes, with the terms interned by bytes.
struct Relations {
    by_predicate: BTreeMap<Vec<u8>, TupleSet>,
    terms: HashMap<Vec<u8>, Term>,
}

impl Relations {
    fn new() -> Self {
        Self {
            by_predicate: BTreeMap::new(),
            terms: HashMap::new(),
        }
    }
    fn intern(&mut self, term: &Term) {
        self.terms
            .entry(bytes(term))
            .or_insert_with(|| term.clone());
    }
    fn intern_pair(&mut self, b: &[u8], term: &Term) {
        self.terms.entry(b.to_vec()).or_insert_with(|| term.clone());
    }
    fn intern_checked(&mut self, term: &Term) -> Result<Vec<u8>, DatalogError> {
        let raw = checked_bytes(term)?;
        self.terms
            .entry(raw.clone())
            .or_insert_with(|| term.clone());
        Ok(raw)
    }
    fn insert(&mut self, predicate: &Term, subject: &Term, object: &Term) -> bool {
        self.intern(predicate);
        self.intern(subject);
        self.intern(object);
        self.by_predicate
            .entry(bytes(predicate))
            .or_default()
            .insert((bytes(subject), bytes(object)))
    }
    fn insert_bytes(
        &mut self,
        pb: &[u8],
        pt: &Term,
        sb: &[u8],
        st: &Term,
        ob: &[u8],
        ot: &Term,
    ) -> bool {
        self.intern_pair(pb, pt);
        self.intern_pair(sb, st);
        self.intern_pair(ob, ot);
        self.by_predicate
            .entry(pb.to_vec())
            .or_default()
            .insert((sb.to_vec(), ob.to_vec()))
    }
    fn lookup(&self, pred: &[u8], sf: Option<&[u8]>, of: Option<&[u8]>) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.by_predicate.get(pred).map_or_else(Vec::new, |set| {
            set.iter()
                .filter(|(s, o)| sf.is_none_or(|x| s == x) && of.is_none_or(|x| o == x))
                .cloned()
                .collect()
        })
    }
    fn contains(&self, pred: &[u8], s: &[u8], o: &[u8]) -> bool {
        self.by_predicate
            .get(pred)
            .is_some_and(|set| set.contains(&(s.to_vec(), o.to_vec())))
    }
    fn tuples(&self, predicate: &Term) -> TupleSet {
        self.by_predicate
            .get(&bytes(predicate))
            .cloned()
            .unwrap_or_default()
    }
    fn term(&self, key: &[u8]) -> Term {
        self.terms.get(key).cloned().unwrap_or_else(|| Term::Typed {
            type_tag: 0,
            bytes: key.to_vec(),
        })
    }
}

fn arg_var(arg: &Arg) -> Option<&str> {
    match arg {
        Arg::Var(var) => Some(var.name()),
        Arg::Const(_) => None,
    }
}

fn validate(program: &Program) -> Result<(), DatalogError> {
    if program.rules.is_empty() || program.rules.len() > MAX_RULES {
        return Err(DatalogError::InvalidProgram(
            "a program carries 1 to MAX_RULES rules",
        ));
    }
    for rule in &program.rules {
        if rule.body.is_empty() || rule.body.len() > MAX_BODY_LITERALS {
            return Err(DatalogError::InvalidProgram(
                "a rule body carries 1 to MAX_BODY_LITERALS literals",
            ));
        }
        let _ = checked_bytes(&rule.head_predicate)?;
        for arg in [&rule.head_subject, &rule.head_object] {
            if let Arg::Const(t) = arg {
                let _ = checked_bytes(t)?;
            }
        }
        for lit in &rule.body {
            let _ = checked_bytes(&lit.predicate)?;
            for arg in [&lit.subject, &lit.object] {
                if let Arg::Const(t) = arg {
                    let _ = checked_bytes(t)?;
                }
            }
        }
        let mut positive_vars: BTreeSet<&str> = BTreeSet::new();
        for literal in rule.body.iter().filter(|l| !l.negated) {
            for arg in [&literal.subject, &literal.object] {
                if let Some(name) = arg_var(arg) {
                    positive_vars.insert(name);
                }
            }
        }
        for arg in [&rule.head_subject, &rule.head_object] {
            if let Some(name) = arg_var(arg)
                && !positive_vars.contains(name)
            {
                return Err(DatalogError::InvalidProgram(
                    "head variable not bound by a positive body literal",
                ));
            }
        }
        for literal in rule.body.iter().filter(|l| l.negated) {
            for arg in [&literal.subject, &literal.object] {
                if let Some(name) = arg_var(arg)
                    && !positive_vars.contains(name)
                {
                    return Err(DatalogError::InvalidProgram(
                        "negated variable not bound by a positive body literal",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Assigns each intensional predicate its stratum, or refuses a program
/// that negates inside a cycle. Relaxation: a head's stratum must be at
/// least each intensional body predicate's stratum, plus one across a
/// negated edge. Positive cycles converge; a negated cycle keeps
/// demanding a higher stratum forever, which the iteration bound turns
/// into [`DatalogError::Unstratified`].
fn stratify(program: &Program) -> Result<BTreeMap<Vec<u8>, u32>, DatalogError> {
    let heads: BTreeSet<Vec<u8>> = program
        .rules
        .iter()
        .map(|r| bytes(&r.head_predicate))
        .collect();
    let mut strata: BTreeMap<Vec<u8>, u32> = heads.iter().map(|h| (h.clone(), 0)).collect();
    for _ in 0..=heads.len() {
        let mut changed = false;
        for rule in &program.rules {
            let head = bytes(&rule.head_predicate);
            for literal in &rule.body {
                let pred = bytes(&literal.predicate);
                if let Some(&body_stratum) = strata.get(&pred) {
                    let need = body_stratum + u32::from(literal.negated);
                    if let Some(entry) = strata.get_mut(&head)
                        && *entry < need
                    {
                        *entry = need;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return Ok(strata);
        }
    }
    Err(DatalogError::Unstratified)
}

type Bindings = BTreeMap<String, Vec<u8>>;

fn unify(arg: &Arg, value: &[u8], bindings: &mut Bindings, terms: &Relations) -> bool {
    match arg {
        Arg::Const(term) => bytes(term) == value,
        Arg::Var(var) => {
            if let Some(bound) = bindings.get(var.name()) {
                bound == value
            } else {
                bindings.insert(var.name().to_owned(), value.to_vec());
                let _ = terms;
                true
            }
        }
    }
}

fn resolve(arg: &Arg, bindings: &Bindings) -> Option<Vec<u8>> {
    match arg {
        Arg::Const(term) => Some(bytes(term)),
        Arg::Var(var) => bindings.get(var.name()).cloned(),
    }
}

/// Evaluates `program` over `snapshot` under `policy` and `limits`.
///
/// # Errors
///
/// [`DatalogError`] for a malformed, unstratified or over-strata
/// program, or a blown derivation or step ceiling.
pub fn evaluate(
    program: &Program,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    limits: &DatalogLimits,
) -> Result<Evaluation, DatalogError> {
    validate(program)?;
    if limits.max_strata == 0 || limits.max_derived_tuples == 0 || limits.max_steps == 0 {
        return Err(DatalogError::InvalidProgram(
            "limits must all be at least 1",
        ));
    }
    let strata = stratify(program)?;
    let used_strata = strata.values().copied().max().unwrap_or(0) + 1;
    if used_strata > limits.max_strata {
        return Err(DatalogError::StrataExceeded {
            strata: used_strata,
        });
    }

    // Extensional relations: only assertions in readable graphs exist.
    let mut edb = Relations::new();
    for assertion in snapshot.stored_assertions() {
        if policy.may_read(&assertion.graph) {
            edb.insert(
                &assertion.triple.predicate,
                &assertion.triple.subject,
                &assertion.triple.object,
            );
        }
    }
    let mut idb = Relations::new();
    for rule in &program.rules {
        idb.intern(&rule.head_predicate);
        for arg in [&rule.head_subject, &rule.head_object] {
            if let Arg::Const(term) = arg {
                idb.intern(term);
            }
        }
        for literal in &rule.body {
            idb.intern(&literal.predicate);
            for arg in [&literal.subject, &literal.object] {
                if let Arg::Const(term) = arg {
                    idb.intern(term);
                }
            }
        }
    }

    let mut scanned = 0_u64;
    let mut derived_total = 0_u32;

    for stratum in 0..used_strata {
        // Fixpoint within the stratum: rules re-run until none derives
        // a new tuple. Negated literals read only lower strata, which
        // are already complete, plus the extensional relations.
        loop {
            let mut grew = false;
            for rule in program
                .rules
                .iter()
                .filter(|r| strata[&bytes(&r.head_predicate)] == stratum)
            {
                // Join the positive literals.
                let mut rows: Vec<Bindings> = vec![Bindings::new()];
                for literal in rule.body.iter().filter(|l| !l.negated) {
                    let candidates: Vec<(Vec<u8>, Vec<u8>)> = {
                        let mut all = edb.tuples(&literal.predicate);
                        all.extend(idb.tuples(&literal.predicate));
                        all.into_iter().collect()
                    };
                    let mut next: Vec<Bindings> = Vec::new();
                    for row in &rows {
                        for (subject, object) in &candidates {
                            scanned += 1;
                            if scanned > limits.max_steps {
                                return Err(DatalogError::BudgetExceeded { scanned });
                            }
                            let mut trial = row.clone();
                            if unify(&literal.subject, subject, &mut trial, &idb)
                                && unify(&literal.object, object, &mut trial, &idb)
                            {
                                next.push(trial);
                            }
                        }
                    }
                    rows = next;
                    if rows.is_empty() {
                        break;
                    }
                }
                // Negation-as-failure over completed relations.
                for literal in rule.body.iter().filter(|l| l.negated) {
                    let existing: TupleSet = {
                        let mut all = edb.tuples(&literal.predicate);
                        all.extend(idb.tuples(&literal.predicate));
                        all
                    };
                    rows.retain(|row| {
                        let key = (
                            resolve(&literal.subject, row).unwrap_or_default(),
                            resolve(&literal.object, row).unwrap_or_default(),
                        );
                        !existing.contains(&key)
                    });
                    if rows.is_empty() {
                        break;
                    }
                }
                for row in &rows {
                    let Some(subject) = resolve(&rule.head_subject, row) else {
                        continue;
                    };
                    let Some(object) = resolve(&rule.head_object, row) else {
                        continue;
                    };
                    let subject_term = idb.term(&subject);
                    let object_term = idb.term(&object);
                    // Terms bound from the snapshot live in the edb
                    // intern table; fall back to it before inserting.
                    let subject_term = if idb.terms.contains_key(&subject) {
                        subject_term
                    } else {
                        edb.term(&subject)
                    };
                    let object_term = if idb.terms.contains_key(&object) {
                        object_term
                    } else {
                        edb.term(&object)
                    };
                    if idb.insert(&rule.head_predicate, &subject_term, &object_term) {
                        derived_total += 1;
                        if derived_total > limits.max_derived_tuples {
                            return Err(DatalogError::DerivedExceeded {
                                derived: derived_total,
                            });
                        }
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
    }

    let mut derived: Vec<DerivedTuple> = Vec::new();
    for (predicate, tuples) in &idb.by_predicate {
        for (subject, object) in tuples {
            derived.push(DerivedTuple {
                predicate: idb.term(predicate),
                subject: idb.term(subject),
                object: idb.term(object),
                stratum: strata[predicate],
            });
        }
    }
    derived.sort_by(|a, b| {
        (bytes(&a.predicate), bytes(&a.subject), bytes(&a.object)).cmp(&(
            bytes(&b.predicate),
            bytes(&b.subject),
            bytes(&b.object),
        ))
    });
    let returned = u32::try_from(derived.len()).unwrap_or(u32::MAX);
    Ok(Evaluation {
        derived,
        strata: used_strata,
        snapshot: snapshot.visible_frontier(policy),
        cost: Cost { scanned, returned },
    })
}

/// Compiled argument with pre-encoded canonical term bytes when constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledArg {
    /// Variable name.
    Var(Variable),
    /// Constant term and its validated canonical CBOR bytes.
    Const {
        /// Constant term.
        term: Term,
        /// Canonical CBOR bytes.
        bytes: Vec<u8>,
    },
}

impl CompiledArg {
    fn compile(arg: &Arg) -> Result<Self, DatalogError> {
        match arg {
            Arg::Var(v) => Ok(Self::Var(v.clone())),
            Arg::Const(t) => Ok(Self::Const {
                term: t.clone(),
                bytes: checked_bytes(t)?,
            }),
        }
    }
    fn to_term_pattern(&self) -> TermPattern {
        match self {
            Self::Var(v) => TermPattern::Var(v.clone()),
            Self::Const { term, .. } => TermPattern::Exact(term.clone()),
        }
    }
}

/// One compiled positive or negated body literal lowered onto [`TriplePattern`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledLiteral {
    /// Relation predicate term.
    pub predicate: Term,
    /// Validated canonical bytes of `predicate`.
    pub predicate_bytes: Vec<u8>,
    /// Compiled subject argument.
    pub subject: CompiledArg,
    /// Compiled object argument.
    pub object: CompiledArg,
    /// Lowered [`TriplePattern`] usable by `GraphQueryIR` / `GraphJoinIR` / `TriplePatternSource`.
    pub pattern: TriplePattern,
    /// Stratum defining this predicate if intensional, or `None` if extensional-only.
    pub idb_stratum: Option<u32>,
}

/// One compiled, range-restricted Datalog rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledRule {
    /// Derived relation term.
    pub head_predicate: Term,
    /// Validated canonical bytes of `head_predicate`.
    pub head_predicate_bytes: Vec<u8>,
    /// Compiled head subject.
    pub head_subject: CompiledArg,
    /// Compiled head object.
    pub head_object: CompiledArg,
    /// Stratum in which this rule executes.
    pub stratum: u32,
    /// Positive conjunction literals lowered to triple patterns.
    pub positive: Vec<CompiledLiteral>,
    /// Negated literals checked after positive conjunction binds variables.
    pub negated: Vec<CompiledLiteral>,
    /// Whether any positive literal depends on a predicate defined in `self.stratum`.
    pub recursive_in_stratum: bool,
}

impl CompiledRule {
    /// Positive body conjunction as a [`Query`], or `None` when empty.
    #[must_use]
    pub fn positive_query(&self) -> Option<Query> {
        if self.positive.is_empty() {
            return None;
        }
        let mut vars = BTreeSet::new();
        for arg in [&self.head_subject, &self.head_object] {
            if let CompiledArg::Var(v) = arg {
                vars.insert(v.clone());
            }
        }
        for lit in &self.positive {
            for arg in [&lit.subject, &lit.object] {
                if let CompiledArg::Var(v) = arg {
                    vars.insert(v.clone());
                }
            }
        }
        Some(Query {
            patterns: self.positive.iter().map(|l| l.pattern.clone()).collect(),
            projection: vars.into_iter().collect(),
            limit: None,
            cursor: None,
        })
    }
}

/// One stratum of compiled Datalog rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledStratum {
    /// Zero-based stratum index.
    pub stratum: u32,
    /// Rules evaluated to fixpoint in this stratum.
    pub rules: Vec<CompiledRule>,
}

/// Validated, stratified, IR-lowered Datalog program ready for [`evaluate_with_source`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledProgram {
    /// Compiled strata in evaluation order (`0..stratum_count`).
    pub strata: Vec<CompiledStratum>,
    /// Mapping from canonical predicate bytes to defining stratum.
    pub stratum_map: BTreeMap<Vec<u8>, u32>,
    /// Total number of strata.
    pub stratum_count: u32,
    /// Set of canonical predicate bytes defined by at least one rule head.
    pub intensional_predicates: BTreeSet<Vec<u8>>,
}

/// Validates, stratifies, and compiles `program` into a [`CompiledProgram`].
///
/// # Errors
///
/// [`DatalogError::InvalidProgram`] or [`DatalogError::Unstratified`].
pub fn compile(program: &Program) -> Result<CompiledProgram, DatalogError> {
    validate(program)?;
    let stratum_map = stratify(program)?;
    let stratum_count = stratum_map.values().copied().max().unwrap_or(0) + 1;
    let intensional_predicates: BTreeSet<Vec<u8>> = stratum_map.keys().cloned().collect();
    let mut grouped: Vec<Vec<CompiledRule>> = vec![Vec::new(); stratum_count as usize];
    for rule in &program.rules {
        let hp = checked_bytes(&rule.head_predicate)?;
        let stratum = stratum_map[&hp];
        let (hs, ho) = (
            CompiledArg::compile(&rule.head_subject)?,
            CompiledArg::compile(&rule.head_object)?,
        );
        let (mut positive, mut negated, mut recursive_in_stratum) = (Vec::new(), Vec::new(), false);
        for lit in &rule.body {
            let pb = checked_bytes(&lit.predicate)?;
            let (subject, object) = (
                CompiledArg::compile(&lit.subject)?,
                CompiledArg::compile(&lit.object)?,
            );
            let idb_stratum = stratum_map.get(&pb).copied();
            if !lit.negated && idb_stratum == Some(stratum) {
                recursive_in_stratum = true;
            }
            let pattern = TriplePattern {
                graph: None,
                subject: Some(subject.to_term_pattern()),
                predicate: Some(TermPattern::Exact(lit.predicate.clone())),
                object: Some(object.to_term_pattern()),
            };
            let c = CompiledLiteral {
                predicate: lit.predicate.clone(),
                predicate_bytes: pb,
                subject,
                object,
                pattern,
                idb_stratum,
            };
            if lit.negated {
                negated.push(c);
            } else {
                positive.push(c);
            }
        }
        grouped[stratum as usize].push(CompiledRule {
            head_predicate: rule.head_predicate.clone(),
            head_predicate_bytes: hp,
            head_subject: hs,
            head_object: ho,
            stratum,
            positive,
            negated,
            recursive_in_stratum,
        });
    }
    let strata = grouped
        .into_iter()
        .enumerate()
        .map(|(i, rules)| CompiledStratum {
            stratum: u32::try_from(i).unwrap_or(u32::MAX),
            rules,
        })
        .collect();
    Ok(CompiledProgram {
        strata,
        stratum_map,
        stratum_count,
        intensional_predicates,
    })
}

fn unify_compiled(arg: &CompiledArg, value: &[u8], b: &mut Bindings) -> bool {
    match arg {
        CompiledArg::Const { bytes, .. } => bytes.as_slice() == value,
        CompiledArg::Var(v) => {
            if let Some(ex) = b.get(v.name()) {
                ex == value
            } else {
                b.insert(v.name().to_owned(), value.to_vec());
                true
            }
        }
    }
}

fn resolve_compiled(arg: &CompiledArg, b: &Bindings) -> Option<Vec<u8>> {
    match arg {
        CompiledArg::Const { bytes, .. } => Some(bytes.clone()),
        CompiledArg::Var(v) => b.get(v.name()).cloned(),
    }
}

fn extend_with_pair(
    lit: &CompiledLiteral,
    row: &Bindings,
    s: &[u8],
    o: &[u8],
    seen: &mut BTreeSet<(Vec<u8>, Vec<u8>)>,
    out: &mut Vec<Bindings>,
) {
    if seen.insert((s.to_vec(), o.to_vec())) {
        let mut trial = row.clone();
        if unify_compiled(&lit.subject, s, &mut trial) && unify_compiled(&lit.object, o, &mut trial)
        {
            out.push(trial);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_rule_delta(
    rule: &CompiledRule,
    delta_pos: Option<usize>,
    prev_delta: &Relations,
    idb: &mut Relations,
    source: &(impl TriplePatternSource + ?Sized),
    policy: &dyn GraphReadPolicy,
    limits: &DatalogLimits,
    scanned: &mut u64,
    derived_total: &mut u32,
    next_delta: &mut Relations,
) -> Result<bool, DatalogError> {
    let mut rows: Vec<Bindings> = vec![Bindings::new()];
    for (idx, lit) in rule.positive.iter().enumerate() {
        let mut next: Vec<Bindings> = Vec::new();
        for row in &rows {
            let (sf, of) = (
                resolve_compiled(&lit.subject, row),
                resolve_compiled(&lit.object, row),
            );
            let mut seen = BTreeSet::new();
            if delta_pos == Some(idx) {
                for (s, o) in prev_delta.lookup(&lit.predicate_bytes, sf.as_deref(), of.as_deref())
                {
                    *scanned += 1;
                    if *scanned > limits.max_steps {
                        return Err(DatalogError::BudgetExceeded { scanned: *scanned });
                    }
                    extend_with_pair(lit, row, &s, &o, &mut seen, &mut next);
                }
            } else {
                let mut after: Option<Vec<u8>> = None;
                let pat = ByteTriplePattern {
                    graph: None,
                    subject: sf.as_deref(),
                    predicate: Some(&lit.predicate_bytes),
                    object: of.as_deref(),
                };
                loop {
                    let lim = usize::try_from(
                        limits
                            .max_steps
                            .saturating_sub(*scanned)
                            .saturating_add(1)
                            .clamp(1, 256),
                    )
                    .unwrap_or(256);
                    let page = source
                        .scan_pattern(&pat, policy, after.as_deref(), lim)
                        .map_err(|_error| DatalogError::InvalidProgram("scan failed"))?;
                    *scanned = scanned.saturating_add(page.scanned_steps);
                    if *scanned > limits.max_steps {
                        return Err(DatalogError::BudgetExceeded { scanned: *scanned });
                    }
                    for a in page.rows {
                        let (sb, ob) = (
                            idb.intern_checked(&a.triple.subject)?,
                            idb.intern_checked(&a.triple.object)?,
                        );
                        extend_with_pair(lit, row, &sb, &ob, &mut seen, &mut next);
                    }
                    match page.next_after {
                        Some(t) => after = Some(t),
                        None => break,
                    }
                }
                if lit.idb_stratum.is_some() {
                    for (s, o) in idb.lookup(&lit.predicate_bytes, sf.as_deref(), of.as_deref()) {
                        *scanned += 1;
                        if *scanned > limits.max_steps {
                            return Err(DatalogError::BudgetExceeded { scanned: *scanned });
                        }
                        extend_with_pair(lit, row, &s, &o, &mut seen, &mut next);
                    }
                }
            }
        }
        rows = next;
        if rows.is_empty() {
            return Ok(false);
        }
    }
    for lit in &rule.negated {
        let mut surviving = Vec::with_capacity(rows.len());
        for row in rows {
            let (sb, ob) = (
                resolve_compiled(&lit.subject, &row).unwrap_or_default(),
                resolve_compiled(&lit.object, &row).unwrap_or_default(),
            );
            if lit.idb_stratum.is_some() && idb.contains(&lit.predicate_bytes, &sb, &ob) {
                continue;
            }
            let (exists, steps) = source
                .contains_pattern(
                    &ByteTriplePattern {
                        graph: None,
                        subject: Some(&sb),
                        predicate: Some(&lit.predicate_bytes),
                        object: Some(&ob),
                    },
                    policy,
                )
                .map_err(|_error| DatalogError::InvalidProgram("negation probe failed"))?;
            *scanned = scanned.saturating_add(steps);
            if *scanned > limits.max_steps {
                return Err(DatalogError::BudgetExceeded { scanned: *scanned });
            }
            if !exists {
                surviving.push(row);
            }
        }
        rows = surviving;
        if rows.is_empty() {
            return Ok(false);
        }
    }
    let mut grew = false;
    for row in &rows {
        let (Some(subj), Some(obj)) = (
            resolve_compiled(&rule.head_subject, row),
            resolve_compiled(&rule.head_object, row),
        ) else {
            continue;
        };
        let (st, ot) = (idb.term(&subj), idb.term(&obj));
        if idb.insert_bytes(
            &rule.head_predicate_bytes,
            &rule.head_predicate,
            &subj,
            &st,
            &obj,
            &ot,
        ) {
            *derived_total += 1;
            if *derived_total > limits.max_derived_tuples {
                return Err(DatalogError::DerivedExceeded {
                    derived: *derived_total,
                });
            }
            next_delta.insert_bytes(
                &rule.head_predicate_bytes,
                &rule.head_predicate,
                &subj,
                &st,
                &obj,
                &ot,
            );
            grew = true;
        }
    }
    Ok(grew)
}

/// Evaluates a compiled Datalog `program` directly against any [`TriplePatternSource`].
///
/// # Errors
///
/// [`DatalogError`] for invalid limits, exceeded ceilings, or source errors.
pub fn evaluate_with_source(
    program: &CompiledProgram,
    source: &(impl TriplePatternSource + ?Sized),
    policy: &dyn GraphReadPolicy,
    limits: &DatalogLimits,
) -> Result<Evaluation, DatalogError> {
    if limits.max_strata == 0 || limits.max_derived_tuples == 0 || limits.max_steps == 0 {
        return Err(DatalogError::InvalidProgram(
            "limits must all be at least 1",
        ));
    }
    if program.stratum_count > limits.max_strata {
        return Err(DatalogError::StrataExceeded {
            strata: program.stratum_count,
        });
    }
    let mut idb = Relations::new();
    for s in &program.strata {
        for r in &s.rules {
            idb.intern_pair(&r.head_predicate_bytes, &r.head_predicate);
            for a in [&r.head_subject, &r.head_object] {
                if let CompiledArg::Const { term, bytes } = a {
                    idb.intern_pair(bytes, term);
                }
            }
            for l in r.positive.iter().chain(r.negated.iter()) {
                idb.intern_pair(&l.predicate_bytes, &l.predicate);
                for a in [&l.subject, &l.object] {
                    if let CompiledArg::Const { term, bytes } = a {
                        idb.intern_pair(bytes, term);
                    }
                }
            }
        }
    }
    let (mut scanned, mut derived_total) = (0_u64, 0_u32);
    for cs in &program.strata {
        let (mut prev_delta, mut round) = (Relations::new(), 0_usize);
        loop {
            let (mut next_delta, mut grew) = (Relations::new(), false);
            for rule in &cs.rules {
                if round == 0 {
                    grew |= eval_rule_delta(
                        rule,
                        None,
                        &prev_delta,
                        &mut idb,
                        source,
                        policy,
                        limits,
                        &mut scanned,
                        &mut derived_total,
                        &mut next_delta,
                    )?;
                } else if rule.recursive_in_stratum {
                    for (pos, lit) in rule.positive.iter().enumerate() {
                        if lit.idb_stratum == Some(cs.stratum) {
                            grew |= eval_rule_delta(
                                rule,
                                Some(pos),
                                &prev_delta,
                                &mut idb,
                                source,
                                policy,
                                limits,
                                &mut scanned,
                                &mut derived_total,
                                &mut next_delta,
                            )?;
                        }
                    }
                }
            }
            if !grew || next_delta.by_predicate.is_empty() {
                break;
            }
            prev_delta = next_delta;
            round += 1;
        }
    }
    let derived: Vec<DerivedTuple> = idb
        .by_predicate
        .iter()
        .flat_map(|(pred, tuples)| {
            tuples.iter().map(|(s, o)| DerivedTuple {
                predicate: idb.term(pred),
                subject: idb.term(s),
                object: idb.term(o),
                stratum: program.stratum_map[pred],
            })
        })
        .collect();
    let snapshot = source
        .visible_frontier(policy)
        .map_err(|_error| DatalogError::InvalidProgram("frontier failed"))?;
    let returned = u32::try_from(derived.len()).unwrap_or(u32::MAX);
    Ok(Evaluation {
        derived,
        strata: program.stratum_count,
        snapshot,
        cost: Cost { scanned, returned },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    use super::super::query::{
        DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion, Variable,
    };
    use super::super::term::{MAX_TERM_BYTES, Term, Triple};
    use super::{
        Arg, DatalogError, DatalogLimits, Literal, Program, Rule, compile, evaluate,
        evaluate_with_source,
    };
    use crate::id_shape::{ContentId, HashProfile};
    use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

    struct SetPolicy {
        allowed: BTreeSet<[u8; 32]>,
        disclosure: DisclosureProfile,
    }
    impl GraphReadPolicy for SetPolicy {
        fn may_read(&self, g: &LogicalGraphId) -> bool {
            self.allowed.contains(g.as_bytes())
        }
        fn authority_generation(&self) -> u64 {
            1
        }
        fn disclosure_profile(&self) -> DisclosureProfile {
            self.disclosure
        }
    }

    fn t(s: &str) -> Term {
        Term::typed(1, s.as_bytes().to_vec())
    }
    fn sa(rec: u8, g: [u8; 32], s: &str, p: &str, o: &str) -> StoredAssertion {
        StoredAssertion {
            record: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [rec; 32],
            )),
            index: 0,
            graph: LogicalGraphId::new(g),
            triple: Triple::new(t(s), t(p), t(o)),
            source_record: None,
        }
    }

    #[test]
    fn oversize_term_and_low_disclosure_fail_closed() {
        let big = Term::typed(1, vec![b'x'; MAX_TERM_BYTES + 1]);
        let bad = Program {
            rules: vec![Rule {
                head_predicate: big,
                head_subject: Arg::Var(Variable::new("x").unwrap()),
                head_object: Arg::Var(Variable::new("y").unwrap()),
                body: vec![Literal {
                    negated: false,
                    predicate: t("e"),
                    subject: Arg::Var(Variable::new("x").unwrap()),
                    object: Arg::Var(Variable::new("y").unwrap()),
                }],
            }],
        };
        assert!(matches!(
            compile(&bad),
            Err(DatalogError::InvalidProgram(_))
        ));

        let prog = Program {
            rules: vec![
                Rule {
                    head_predicate: t("reach"),
                    head_subject: Arg::Var(Variable::new("x").unwrap()),
                    head_object: Arg::Var(Variable::new("y").unwrap()),
                    body: vec![Literal {
                        negated: false,
                        predicate: t("edge"),
                        subject: Arg::Var(Variable::new("x").unwrap()),
                        object: Arg::Var(Variable::new("y").unwrap()),
                    }],
                },
                Rule {
                    head_predicate: t("reach"),
                    head_subject: Arg::Var(Variable::new("x").unwrap()),
                    head_object: Arg::Var(Variable::new("z").unwrap()),
                    body: vec![
                        Literal {
                            negated: false,
                            predicate: t("edge"),
                            subject: Arg::Var(Variable::new("x").unwrap()),
                            object: Arg::Var(Variable::new("y").unwrap()),
                        },
                        Literal {
                            negated: false,
                            predicate: t("reach"),
                            subject: Arg::Var(Variable::new("y").unwrap()),
                            object: Arg::Var(Variable::new("z").unwrap()),
                        },
                    ],
                },
            ],
        };
        let compiled = compile(&prog).unwrap();
        assert!(compiled.strata[0].rules[0].positive_query().is_some());
        let (g1, g2) = ([1u8; 32], [2u8; 32]);
        let s_pub = Snapshot::new(vec![sa(1, g1, "a", "edge", "b")]);
        let s_mix = Snapshot::new(vec![
            sa(1, g1, "a", "edge", "b"),
            sa(2, g2, "b", "edge", "c"),
        ]);
        let pol = SetPolicy {
            allowed: BTreeSet::from([g1]),
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let lim = DatalogLimits {
            max_strata: 4,
            max_derived_tuples: 64,
            max_steps: 512,
        };
        let r_pub = evaluate_with_source(&compiled, &s_pub, &pol, &lim).unwrap();
        let r_mix = evaluate_with_source(&compiled, &s_mix, &pol, &lim).unwrap();
        assert_eq!(r_pub.derived, r_mix.derived);
        assert_eq!(r_pub.snapshot, r_mix.snapshot);
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, cases: 48, ..ProptestConfig::default() })]
        /// Oracle: compiled `evaluate_with_source` over `Snapshot` matches `datalog::evaluate`
        /// tuple-for-tuple across stratified recursive + negated programs.
        #[test]
        fn compiled_evaluate_with_source_matches_snapshot_oracle(
            edges in prop::collection::vec((0u8..2, 0u8..4, 0u8..4), 0..10),
            blocked in prop::collection::vec((0u8..2, 0u8..4), 0..4),
        ) {
            let mut rows = Vec::new();
            for (i, (g, a, b)) in edges.into_iter().enumerate() {
                rows.push(sa(u8::try_from(i + 1).unwrap(), [g; 32], &format!("n{a}"), "edge", &format!("n{b}")));
            }
            for (i, (g, a)) in blocked.into_iter().enumerate() {
                rows.push(sa(u8::try_from(i + 100).unwrap(), [g; 32], &format!("n{a}"), "blk", &format!("n{a}")));
            }
            let snap = Snapshot::new(rows);
            let prog = Program { rules: vec![
                Rule { head_predicate: t("r"), head_subject: Arg::Var(Variable::new("x").unwrap()), head_object: Arg::Var(Variable::new("y").unwrap()),
                    body: vec![Literal { negated: false, predicate: t("edge"), subject: Arg::Var(Variable::new("x").unwrap()), object: Arg::Var(Variable::new("y").unwrap()) }] },
                Rule { head_predicate: t("r"), head_subject: Arg::Var(Variable::new("x").unwrap()), head_object: Arg::Var(Variable::new("z").unwrap()),
                    body: vec![Literal { negated: false, predicate: t("edge"), subject: Arg::Var(Variable::new("x").unwrap()), object: Arg::Var(Variable::new("y").unwrap()) },
                        Literal { negated: false, predicate: t("r"), subject: Arg::Var(Variable::new("y").unwrap()), object: Arg::Var(Variable::new("z").unwrap()) }] },
                Rule { head_predicate: t("ok"), head_subject: Arg::Var(Variable::new("x").unwrap()), head_object: Arg::Var(Variable::new("y").unwrap()),
                    body: vec![Literal { negated: false, predicate: t("r"), subject: Arg::Var(Variable::new("x").unwrap()), object: Arg::Var(Variable::new("y").unwrap()) },
                        Literal { negated: true, predicate: t("blk"), subject: Arg::Var(Variable::new("y").unwrap()), object: Arg::Var(Variable::new("y").unwrap()) }] },
            ] };
            let pol = SetPolicy { allowed: BTreeSet::from([[0u8; 32]]), disclosure: DisclosureProfile::LowDisclosure };
            let lim = DatalogLimits { max_strata: 4, max_derived_tuples: 128, max_steps: 4096 };
            let expected = evaluate(&prog, &snap, &pol, &lim).unwrap();
            let got = evaluate_with_source(&compile(&prog).unwrap(), &snap, &pol, &lim).unwrap();
            prop_assert_eq!(got.derived, expected.derived);
            prop_assert_eq!(got.snapshot, expected.snapshot);
        }
    }
}
