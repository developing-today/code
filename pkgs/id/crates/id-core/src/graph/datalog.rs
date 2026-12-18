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
//! in. Compiling programs onto GraphQueryIR is future work on #21524;
//! this module is the bounded evaluation surface itself.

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

fn checked_bytes(term: &Term) -> Result<Vec<u8>, DatalogError> {
    term.to_bytes()
        .map_err(|_| DatalogError::InvalidProgram("term exceeds maximum encoded byte length"))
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

    fn collect_vars(&self, out: &mut BTreeSet<Variable>) {
        if let Self::Var(v) = self {
            out.insert(v.clone());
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
    /// Returns the positive body conjunction as a [`Query`] over all readable graphs,
    /// projecting all variables referenced by the head and positive body, or `None` if the
    /// rule has zero positive literals.
    #[must_use]
    pub fn positive_query(&self) -> Option<Query> {
        if self.positive.is_empty() {
            return None;
        }
        let mut vars = BTreeSet::new();
        self.head_subject.collect_vars(&mut vars);
        self.head_object.collect_vars(&mut vars);
        for lit in &self.positive {
            lit.subject.collect_vars(&mut vars);
            lit.object.collect_vars(&mut vars);
        }
        Some(Query {
            patterns: self.positive.iter().map(|l| l.pattern.clone()).collect(),
            projection: vars.into_iter().collect(),
            limit: None,
            cursor: None,
        })
    }
}

/// One stratified fixpoint stratum of compiled rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledStratum {
    /// Stratum index (0-based).
    pub stratum: u32,
    /// Rules belonging to this stratum.
    pub rules: Vec<CompiledRule>,
}

/// Validated, stratified Datalog program lowered onto [`TriplePattern`] conjunctions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledProgram {
    strata: Vec<CompiledStratum>,
    stratum_map: BTreeMap<Vec<u8>, u32>,
    stratum_count: u32,
    intensional_predicates: BTreeSet<Vec<u8>>,
}

impl CompiledProgram {
    /// Stratified rule groups in execution order.
    #[must_use]
    pub fn strata(&self) -> &[CompiledStratum] {
        &self.strata
    }

    /// Total number of strata.
    #[must_use]
    pub const fn stratum_count(&self) -> u32 {
        self.stratum_count
    }

    /// Canonical predicate byte keys of all intensional relations.
    #[must_use]
    pub const fn intensional_predicates(&self) -> &BTreeSet<Vec<u8>> {
        &self.intensional_predicates
    }
}

type TupleSet = BTreeSet<(Vec<u8>, Vec<u8>)>;

/// Relations keyed by predicate bytes with subject/object secondary maps for indexed IDB joins.
struct Relations {
    by_predicate: BTreeMap<Vec<u8>, TupleSet>,
    by_pred_sub: BTreeMap<(Vec<u8>, Vec<u8>), BTreeSet<Vec<u8>>>,
    by_pred_obj: BTreeMap<(Vec<u8>, Vec<u8>), BTreeSet<Vec<u8>>>,
    terms: HashMap<Vec<u8>, Term>,
}

impl Relations {
    fn new() -> Self {
        Self {
            by_predicate: BTreeMap::new(),
            by_pred_sub: BTreeMap::new(),
            by_pred_obj: BTreeMap::new(),
            terms: HashMap::new(),
        }
    }

    fn intern_pair(&mut self, bytes: &[u8], term: &Term) {
        if !self.terms.contains_key(bytes) {
            self.terms.insert(bytes.to_vec(), term.clone());
        }
    }

    fn intern_checked(&mut self, term: &Term) -> Result<Vec<u8>, DatalogError> {
        let b = checked_bytes(term)?;
        self.intern_pair(&b, term);
        Ok(b)
    }

    fn insert_bytes(
        &mut self,
        pred_bytes: &[u8],
        pred_term: &Term,
        subj_bytes: &[u8],
        subj_term: &Term,
        obj_bytes: &[u8],
        obj_term: &Term,
    ) -> bool {
        self.intern_pair(pred_bytes, pred_term);
        self.intern_pair(subj_bytes, subj_term);
        self.intern_pair(obj_bytes, obj_term);
        let inserted = self
            .by_predicate
            .entry(pred_bytes.to_vec())
            .or_default()
            .insert((subj_bytes.to_vec(), obj_bytes.to_vec()));
        if inserted {
            self.by_pred_sub
                .entry((pred_bytes.to_vec(), subj_bytes.to_vec()))
                .or_default()
                .insert(obj_bytes.to_vec());
            self.by_pred_obj
                .entry((pred_bytes.to_vec(), obj_bytes.to_vec()))
                .or_default()
                .insert(subj_bytes.to_vec());
        }
        inserted
    }

    fn contains(&self, predicate: &[u8], subject: &[u8], object: &[u8]) -> bool {
        self.by_predicate
            .get(predicate)
            .is_some_and(|set| set.contains(&(subject.to_vec(), object.to_vec())))
    }

    fn lookup(&self, predicate: &[u8], subject: Option<&[u8]>, object: Option<&[u8]>) -> Vec<(Vec<u8>, Vec<u8>)> {
        match (subject, object) {
            (Some(s), Some(o)) => {
                if self.contains(predicate, s, o) {
                    vec![(s.to_vec(), o.to_vec())]
                } else {
                    Vec::new()
                }
            }
            (Some(s), None) => self
                .by_pred_sub
                .get(&(predicate.to_vec(), s.to_vec()))
                .map(|objs| objs.iter().map(|o| (s.to_vec(), o.clone())).collect())
                .unwrap_or_default(),
            (None, Some(o)) => self
                .by_pred_obj
                .get(&(predicate.to_vec(), o.to_vec()))
                .map(|subjs| subjs.iter().map(|s| (s.clone(), o.to_vec())).collect())
                .unwrap_or_default(),
            (None, None) => self
                .by_predicate
                .get(predicate)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default(),
        }
    }

    fn is_empty(&self) -> bool {
        self.by_predicate.is_empty()
    }

    fn term(&self, key: &[u8]) -> Term {
        self.terms
            .get(key)
            .cloned()
            .unwrap_or_else(|| Term::from_bytes(key).unwrap_or_else(|_| Term::Typed {
                type_tag: 0,
                bytes: key.to_vec(),
            }))
    }
}

fn arg_var(arg: &Arg) -> Option<&str> {
    match arg {
        Arg::Var(var) => Some(var.name()),
        Arg::Const(_) => None,
    }
}

fn validate_arg_term(arg: &Arg) -> Result<(), DatalogError> {
    if let Arg::Const(term) = arg {
        let _ = checked_bytes(term)?;
    }
    Ok(())
}

fn validate(program: &Program) -> Result<(), DatalogError> {
    if program.rules.is_empty() || program.rules.len() > MAX_RULES {
        return Err(DatalogError::InvalidProgram(
            "a program carries 1 to MAX_RULES rules",
        ));
    }
    for rule in &program.rules {
        let _ = checked_bytes(&rule.head_predicate)?;
        validate_arg_term(&rule.head_subject)?;
        validate_arg_term(&rule.head_object)?;
        if rule.body.is_empty() || rule.body.len() > MAX_BODY_LITERALS {
            return Err(DatalogError::InvalidProgram(
                "a rule body carries 1 to MAX_BODY_LITERALS literals",
            ));
        }
        let mut positive_vars: BTreeSet<&str> = BTreeSet::new();
        for literal in &rule.body {
            let _ = checked_bytes(&literal.predicate)?;
            validate_arg_term(&literal.subject)?;
            validate_arg_term(&literal.object)?;
            if !literal.negated {
                for arg in [&literal.subject, &literal.object] {
                    if let Some(name) = arg_var(arg) {
                        positive_vars.insert(name);
                    }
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
/// that negates inside a cycle.
fn stratify(program: &Program) -> Result<BTreeMap<Vec<u8>, u32>, DatalogError> {
    let mut heads = BTreeSet::new();
    for rule in &program.rules {
        heads.insert(checked_bytes(&rule.head_predicate)?);
    }
    let mut strata: BTreeMap<Vec<u8>, u32> = heads.iter().map(|h| (h.clone(), 0)).collect();
    for _ in 0..=heads.len() {
        let mut changed = false;
        for rule in &program.rules {
            let head = checked_bytes(&rule.head_predicate)?;
            for literal in &rule.body {
                let pred = checked_bytes(&literal.predicate)?;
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

/// Validates, stratifies, and compiles `program` into a [`CompiledProgram`]
/// whose rules lower onto [`TriplePattern`] conjunctions and bounded probes.
///
/// # Errors
///
/// [`DatalogError::InvalidProgram`] on invalid rules, unbound variables, or
/// terms exceeding [`super::term::MAX_TERM_BYTES`], and [`DatalogError::Unstratified`]
/// when negation occurs inside a dependency cycle.
pub fn compile(program: &Program) -> Result<CompiledProgram, DatalogError> {
    validate(program)?;
    let stratum_map = stratify(program)?;
    let stratum_count = stratum_map.values().copied().max().unwrap_or(0) + 1;
    let intensional_predicates: BTreeSet<Vec<u8>> = stratum_map.keys().cloned().collect();

    let mut grouped: Vec<Vec<CompiledRule>> = vec![Vec::new(); stratum_count as usize];
    for rule in &program.rules {
        let head_predicate_bytes = checked_bytes(&rule.head_predicate)?;
        let stratum = stratum_map[&head_predicate_bytes];
        let head_subject = CompiledArg::compile(&rule.head_subject)?;
        let head_object = CompiledArg::compile(&rule.head_object)?;
        let mut positive = Vec::new();
        let mut negated = Vec::new();
        let mut recursive_in_stratum = false;

        for literal in &rule.body {
            let predicate_bytes = checked_bytes(&literal.predicate)?;
            let subject = CompiledArg::compile(&literal.subject)?;
            let object = CompiledArg::compile(&literal.object)?;
            let idb_stratum = stratum_map.get(&predicate_bytes).copied();
            if !literal.negated && idb_stratum == Some(stratum) {
                recursive_in_stratum = true;
            }
            let pattern = TriplePattern {
                graph: None,
                subject: Some(subject.to_term_pattern()),
                predicate: Some(TermPattern::Exact(literal.predicate.clone())),
                object: Some(object.to_term_pattern()),
            };
            let compiled = CompiledLiteral {
                predicate: literal.predicate.clone(),
                predicate_bytes,
                subject,
                object,
                pattern,
                idb_stratum,
            };
            if literal.negated {
                negated.push(compiled);
            } else {
                positive.push(compiled);
            }
        }

        grouped[stratum as usize].push(CompiledRule {
            head_predicate: rule.head_predicate.clone(),
            head_predicate_bytes,
            head_subject,
            head_object,
            stratum,
            positive,
            negated,
            recursive_in_stratum,
        });
    }

    let strata = grouped
        .into_iter()
        .enumerate()
        .map(|(idx, rules)| CompiledStratum {
            stratum: u32::try_from(idx).unwrap_or(u32::MAX),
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

type Bindings = BTreeMap<String, Vec<u8>>;

fn unify_compiled(arg: &CompiledArg, value: &[u8], bindings: &mut Bindings) -> bool {
    match arg {
        CompiledArg::Const { bytes, .. } => bytes.as_slice() == value,
        CompiledArg::Var(var) => match bindings.get(var.name()) {
            Some(bound) => bound == value,
            None => {
                bindings.insert(var.name().to_owned(), value.to_vec());
                true
            }
        },
    }
}

fn resolve_compiled(arg: &CompiledArg, bindings: &Bindings) -> Option<Vec<u8>> {
    match arg {
        CompiledArg::Const { bytes, .. } => Some(bytes.clone()),
        CompiledArg::Var(var) => bindings.get(var.name()).cloned(),
    }
}

fn query_edb_for_literal(
    lit: &CompiledLiteral,
    subject_filter: Option<&[u8]>,
    object_filter: Option<&[u8]>,
    source: &(impl TriplePatternSource + ?Sized),
    policy: &dyn GraphReadPolicy,
    limits: &DatalogLimits,
    scanned: &mut u64,
    intern: &mut Relations,
) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DatalogError> {
    let mut out = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    let byte_pat = ByteTriplePattern {
        graph: None,
        subject: subject_filter,
        predicate: Some(lit.predicate_bytes.as_slice()),
        object: object_filter,
    };

    loop {
        let remaining = limits.max_steps.saturating_sub(*scanned);
        let page_limit = usize::try_from(remaining.saturating_add(1).clamp(1, 256)).unwrap_or(256);
        let page = source
            .scan_pattern(&byte_pat, policy, after.as_deref(), page_limit)
            .map_err(|_| DatalogError::InvalidProgram("triple pattern scan failed"))?;
        *scanned = scanned.saturating_add(page.scanned_steps);
        if *scanned > limits.max_steps {
            return Err(DatalogError::BudgetExceeded { scanned: *scanned });
        }
        for assertion in page.rows {
            let s_bytes = intern.intern_checked(&assertion.triple.subject)?;
            let o_bytes = intern.intern_checked(&assertion.triple.object)?;
            out.push((s_bytes, o_bytes));
        }
        match page.next_after {
            Some(tok) => after = Some(tok),
            None => break,
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_rule_with_delta_pos(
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
    for (idx, literal) in rule.positive.iter().enumerate() {
        let mut next: Vec<Bindings> = Vec::new();
        for row in &rows {
            let s_filter = resolve_compiled(&literal.subject, row);
            let o_filter = resolve_compiled(&literal.object, row);
            let mut seen_pairs = BTreeSet::new();

            if delta_pos == Some(idx) {
                let delta_tuples = prev_delta.lookup(
                    &literal.predicate_bytes,
                    s_filter.as_deref(),
                    o_filter.as_deref(),
                );
                for (subject, object) in delta_tuples {
                    *scanned += 1;
                    if *scanned > limits.max_steps {
                        return Err(DatalogError::BudgetExceeded { scanned: *scanned });
                    }
                    if seen_pairs.insert((subject.clone(), object.clone())) {
                        let mut trial = row.clone();
                        if unify_compiled(&literal.subject, &subject, &mut trial)
                            && unify_compiled(&literal.object, &object, &mut trial)
                        {
                            next.push(trial);
                        }
                    }
                }
            } else {
                let edb_tuples = query_edb_for_literal(
                    literal,
                    s_filter.as_deref(),
                    o_filter.as_deref(),
                    source,
                    policy,
                    limits,
                    scanned,
                    idb,
                )?;
                for (subject, object) in edb_tuples {
                    if seen_pairs.insert((subject.clone(), object.clone())) {
                        let mut trial = row.clone();
                        if unify_compiled(&literal.subject, &subject, &mut trial)
                            && unify_compiled(&literal.object, &object, &mut trial)
                        {
                            next.push(trial);
                        }
                    }
                }
                if literal.idb_stratum.is_some() {
                    let idb_tuples = idb.lookup(
                        &literal.predicate_bytes,
                        s_filter.as_deref(),
                        o_filter.as_deref(),
                    );
                    for (subject, object) in idb_tuples {
                        *scanned += 1;
                        if *scanned > limits.max_steps {
                            return Err(DatalogError::BudgetExceeded { scanned: *scanned });
                        }
                        if seen_pairs.insert((subject.clone(), object.clone())) {
                            let mut trial = row.clone();
                            if unify_compiled(&literal.subject, &subject, &mut trial)
                                && unify_compiled(&literal.object, &object, &mut trial)
                            {
                                next.push(trial);
                            }
                        }
                    }
                }
            }
        }
        rows = next;
        if rows.is_empty() {
            return Ok(false);
        }
    }

    for literal in &rule.negated {
        let mut surviving = Vec::with_capacity(rows.len());
        for row in rows {
            let s_bytes = resolve_compiled(&literal.subject, &row).unwrap_or_default();
            let o_bytes = resolve_compiled(&literal.object, &row).unwrap_or_default();
            if literal.idb_stratum.is_some() && idb.contains(&literal.predicate_bytes, &s_bytes, &o_bytes)
            {
                continue;
            }
            let (exists, probe_steps) = source
                .contains_pattern(
                    &ByteTriplePattern {
                        graph: None,
                        subject: Some(s_bytes.as_slice()),
                        predicate: Some(literal.predicate_bytes.as_slice()),
                        object: Some(o_bytes.as_slice()),
                    },
                    policy,
                )
                .map_err(|_| DatalogError::InvalidProgram("negation existence probe failed"))?;
            *scanned = scanned.saturating_add(probe_steps);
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
        let Some(subject) = resolve_compiled(&rule.head_subject, row) else {
            continue;
        };
        let Some(object) = resolve_compiled(&rule.head_object, row) else {
            continue;
        };
        let subject_term = idb.term(&subject);
        let object_term = idb.term(&object);
        if idb.insert_bytes(
            &rule.head_predicate_bytes,
            &rule.head_predicate,
            &subject,
            &subject_term,
            &object,
            &object_term,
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
                &subject,
                &subject_term,
                &object,
                &object_term,
            );
            grew = true;
        }
    }
    Ok(grew)
}

/// Evaluates a compiled Datalog `program` directly against any [`TriplePatternSource`]
/// under `policy` and `limits`, without copying the full snapshot upfront.
///
/// # Errors
///
/// [`DatalogError`] for invalid limits, exceeded strata/derivation/step ceilings, or source errors.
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
    for stratum in &program.strata {
        for rule in &stratum.rules {
            idb.intern_pair(&rule.head_predicate_bytes, &rule.head_predicate);
            for arg in [&rule.head_subject, &rule.head_object] {
                if let CompiledArg::Const { term, bytes } = arg {
                    idb.intern_pair(bytes, term);
                }
            }
            for literal in rule.positive.iter().chain(rule.negated.iter()) {
                idb.intern_pair(&literal.predicate_bytes, &literal.predicate);
                for arg in [&literal.subject, &literal.object] {
                    if let CompiledArg::Const { term, bytes } = arg {
                        idb.intern_pair(bytes, term);
                    }
                }
            }
        }
    }

    let mut scanned = 0_u64;
    let mut derived_total = 0_u32;

    for compiled_stratum in &program.strata {
        let stratum = compiled_stratum.stratum;
        let mut prev_delta = Relations::new();
        let mut round = 0_usize;
        loop {
            let mut next_delta = Relations::new();
            let mut grew = false;
            for rule in &compiled_stratum.rules {
                if round == 0 {
                    if evaluate_rule_with_delta_pos(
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
                    )? {
                        grew = true;
                    }
                } else if rule.recursive_in_stratum {
                    for (pos, lit) in rule.positive.iter().enumerate() {
                        if lit.idb_stratum == Some(stratum)
                            && evaluate_rule_with_delta_pos(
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
                            )?
                        {
                            grew = true;
                        }
                    }
                }
            }
            if !grew || next_delta.is_empty() {
                break;
            }
            prev_delta = next_delta;
            round += 1;
        }
    }

    let mut derived: Vec<DerivedTuple> = Vec::new();
    for (predicate, tuples) in &idb.by_predicate {
        for (subject, object) in tuples {
            derived.push(DerivedTuple {
                predicate: idb.term(predicate),
                subject: idb.term(subject),
                object: idb.term(object),
                stratum: program.stratum_map[predicate],
            });
        }
    }
    let snapshot = source
        .visible_frontier(policy)
        .map_err(|_| DatalogError::InvalidProgram("unable to compute readable frontier"))?;
    let returned = u32::try_from(derived.len()).unwrap_or(u32::MAX);
    Ok(Evaluation {
        derived,
        strata: program.stratum_count,
        snapshot,
        cost: Cost { scanned, returned },
    })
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
    let compiled = compile(program)?;
    evaluate_with_source(&compiled, snapshot, policy, limits)
}
