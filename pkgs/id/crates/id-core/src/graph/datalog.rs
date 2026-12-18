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
use super::query::{Cost, GraphReadPolicy, Snapshot, Variable};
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
                write!(f, "datalog evaluation stopped after {scanned} steps, over budget")
            }
        }
    }
}

impl std::error::Error for DatalogError {}

fn bytes(term: &Term) -> Vec<u8> {
    term.to_bytes().unwrap_or_default()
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
        self.terms.entry(bytes(term)).or_insert_with(|| term.clone());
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

    fn tuples(&self, predicate: &Term) -> TupleSet {
        self.by_predicate
            .get(&bytes(predicate))
            .cloned()
            .unwrap_or_default()
    }

    fn term(&self, key: &[u8]) -> Term {
        self.terms
            .get(key)
            .cloned()
            .unwrap_or(Term::Typed {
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
        let mut positive_vars: BTreeSet<&str> = BTreeSet::new();
        for literal in rule.body.iter().filter(|l| !l.negated) {
            for arg in [&literal.subject, &literal.object] {
                if let Some(name) = arg_var(arg) {
                    positive_vars.insert(name);
                }
            }
        }
        for arg in [&rule.head_subject, &rule.head_object] {
            if let Some(name) = arg_var(arg) {
                if !positive_vars.contains(name) {
                    return Err(DatalogError::InvalidProgram(
                        "head variable not bound by a positive body literal",
                    ));
                }
            }
        }
        for literal in rule.body.iter().filter(|l| l.negated) {
            for arg in [&literal.subject, &literal.object] {
                if let Some(name) = arg_var(arg) {
                    if !positive_vars.contains(name) {
                        return Err(DatalogError::InvalidProgram(
                            "negated variable not bound by a positive body literal",
                        ));
                    }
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
    let mut strata: BTreeMap<Vec<u8>, u32> =
        heads.iter().map(|h| (h.clone(), 0)).collect();
    for _ in 0..=heads.len() {
        let mut changed = false;
        for rule in &program.rules {
            let head = bytes(&rule.head_predicate);
            for literal in &rule.body {
                let pred = bytes(&literal.predicate);
                if let Some(&body_stratum) = strata.get(&pred) {
                    let need = body_stratum + u32::from(literal.negated);
                    if let Some(entry) = strata.get_mut(&head) {
                        if *entry < need {
                            *entry = need;
                            changed = true;
                        }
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
        Arg::Var(var) => match bindings.get(var.name()) {
            Some(bound) => bound == value,
            None => {
                bindings.insert(var.name().to_owned(), value.to_vec());
                let _ = terms;
                true
            }
        },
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
        cost: Cost {
            scanned,
            returned,
        },
    })
}
