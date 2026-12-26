//! Declared per-query capability budgets, enforced and journaled
//! (IDEA-0541, #22865).
//!
//! [`super::query::Profile`] is the operator's ceiling for every query on a
//! host. A capability that lets someone query a graph also declares its own,
//! smaller [`QueryBudget`]: how many index steps, result rows and pages one
//! query may use across its whole cursor chain, and how much wall time.
//! [`BudgetedSession`] runs each page under the narrower of the two, and
//! when any dimension runs out it appends a [`BudgetExhaustion`] to an
//! [`ExhaustionJournal`] and refuses the page. A runaway query is then a
//! visible capability event with a record, not a hang.
//!
//! - **Scanned** narrows the page's step budget to what is left, so the
//!   evaluator itself stops at the declared limit.
//! - **Rows** is the result fan-out: rows across all pages. It narrows the
//!   page's row ceiling and limit to what is left.
//! - **Pages** bounds how far a cursor chain may continue.
//! - **Elapsed** is measured with a caller-supplied clock around each page.
//!   The evaluator cannot be pre-empted, so a page that finishes past the
//!   time budget is withheld, cursor and all, and the session ends.
//!
//! Once a session has recorded an exhaustion it refuses every further page
//! with the same record and appends nothing more, so a client retrying in a
//! loop cannot flood the journal.
//!
//! The journal is a bounded, hash-chained list: each record names the digest
//! of the one before it, so a store that appends records to a durable log can
//! check that none was dropped or altered.

use std::collections::VecDeque;

use super::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, TriplePatternSource, run_with_source,
};
use crate::canonical_cbor::{Value, encode_canonical};

/// The most records an [`ExhaustionJournal`] keeps in memory; older ones are
/// dropped first, their digests still chained.
pub const MAX_JOURNAL_RECORDS: usize = 1_024;

const RECORD_DOMAIN: &[u8] = b"id/graph-query-budget-exhaustion/v1\0";
const RECORD_VERSION: u64 = 1;

/// A capability's declared budget for one query and its cursor chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryBudget {
    /// Index steps across all pages.
    pub max_scanned: u64,
    /// Result rows across all pages.
    pub max_rows: u32,
    /// Pages, the first included.
    pub max_pages: u32,
    /// Wall time across all pages, in milliseconds.
    pub max_elapsed_ms: u64,
}

impl QueryBudget {
    /// Whether every dimension allows at least something.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.max_scanned > 0 && self.max_rows > 0 && self.max_pages > 0 && self.max_elapsed_ms > 0
    }
}

/// Which declared limit ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BudgetDimension {
    /// Index steps.
    Scanned,
    /// Result rows.
    Rows,
    /// Pages.
    Pages,
    /// Wall time.
    Elapsed,
}

impl BudgetDimension {
    /// A stable name for logs and records.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scanned => "scanned",
            Self::Rows => "rows",
            Self::Pages => "pages",
            Self::Elapsed => "elapsed",
        }
    }
}

/// One journaled budget exhaustion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetExhaustion {
    /// Position in the journal, from 0.
    pub seq: u64,
    /// The digest of the record before it (all zero for the first).
    pub prev: [u8; 32],
    /// The capability the budget belongs to.
    pub capability: [u8; 32],
    /// The query's digest ([`Query::digest`]).
    pub query: [u8; 32],
    /// The dimension that ran out.
    pub dimension: BudgetDimension,
    /// Its declared limit.
    pub limit: u64,
    /// What had been used when it ran out.
    pub used: u64,
    /// The caller's clock, in milliseconds, when it ran out.
    pub at_ms: u64,
}

impl BudgetExhaustion {
    /// The canonical encoding of the record.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        encode_canonical(&Value::Array(vec![
            Value::UInt(RECORD_VERSION),
            Value::UInt(self.seq),
            Value::Bytes(self.prev.to_vec()),
            Value::Bytes(self.capability.to_vec()),
            Value::Bytes(self.query.to_vec()),
            Value::Text(self.dimension.name().to_owned()),
            Value::UInt(self.limit),
            Value::UInt(self.used),
            Value::UInt(self.at_ms),
        ]))
        .unwrap_or_default()
    }

    /// The record's digest, which the next record names as `prev`.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(RECORD_DOMAIN);
        hasher.update(&self.canonical_bytes());
        *hasher.finalize().as_bytes()
    }
}

/// A bounded, hash-chained journal of budget exhaustions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExhaustionJournal {
    records: VecDeque<BudgetExhaustion>,
    head: [u8; 32],
    next_seq: u64,
}

impl ExhaustionJournal {
    /// An empty journal.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The records kept, oldest first.
    pub fn records(&self) -> impl Iterator<Item = &BudgetExhaustion> {
        self.records.iter()
    }

    /// How many records were ever appended.
    #[must_use]
    pub const fn appended(&self) -> u64 {
        self.next_seq
    }

    /// The digest of the newest record (all zero when empty).
    #[must_use]
    pub const fn head(&self) -> [u8; 32] {
        self.head
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn append(
        &mut self,
        capability: [u8; 32],
        query: [u8; 32],
        dimension: BudgetDimension,
        limit: u64,
        used: u64,
        at_ms: u64,
    ) -> BudgetExhaustion {
        let record = BudgetExhaustion {
            seq: self.next_seq,
            prev: self.head,
            capability,
            query,
            dimension,
            limit,
            used,
            at_ms,
        };
        self.head = record.digest();
        self.next_seq += 1;
        if self.records.len() >= MAX_JOURNAL_RECORDS {
            self.records.pop_front();
        }
        self.records.push_back(record);
        record
    }

    /// Whether the kept records chain to one another and to [`Self::head`].
    #[must_use]
    pub fn verify_chain(&self) -> bool {
        let mut expected: Option<[u8; 32]> = None;
        let mut expected_seq: Option<u64> = None;
        for record in &self.records {
            if expected.is_some_and(|prev| prev != record.prev)
                || expected_seq.is_some_and(|seq| seq != record.seq)
            {
                return false;
            }
            expected = Some(record.digest());
            expected_seq = Some(record.seq + 1);
        }
        expected.is_none_or(|last| last == self.head)
    }
}

/// Why [`BudgetedSession::run_page`] returned no page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetedError {
    /// The declared budget allows nothing.
    InvalidBudget,
    /// The query itself was refused for a reason other than its budget.
    Query(QueryError),
    /// A declared limit ran out; the record was journaled.
    Exhausted(Box<BudgetExhaustion>),
}

/// One query's budget account across its cursor chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetedSession {
    capability: [u8; 32],
    budget: QueryBudget,
    scanned: u64,
    rows: u64,
    pages: u32,
    elapsed_ms: u64,
    exhausted: Option<BudgetExhaustion>,
}

impl BudgetedSession {
    /// A session for `capability` under `budget`.
    #[must_use]
    pub const fn new(capability: [u8; 32], budget: QueryBudget) -> Self {
        Self {
            capability,
            budget,
            scanned: 0,
            rows: 0,
            pages: 0,
            elapsed_ms: 0,
            exhausted: None,
        }
    }

    /// Steps, rows, pages and milliseconds used so far.
    #[must_use]
    pub const fn used(&self) -> (u64, u64, u32, u64) {
        (self.scanned, self.rows, self.pages, self.elapsed_ms)
    }

    /// The exhaustion that ended the session, if any.
    #[must_use]
    pub const fn exhausted(&self) -> Option<&BudgetExhaustion> {
        self.exhausted.as_ref()
    }

    fn exhaust(
        &mut self,
        journal: &mut ExhaustionJournal,
        query: &Query,
        dimension: BudgetDimension,
        limit: u64,
        used: u64,
        at_ms: u64,
    ) -> BudgetedError {
        let record = journal.append(
            self.capability,
            query.digest(),
            dimension,
            limit,
            used,
            at_ms,
        );
        self.exhausted = Some(record);
        BudgetedError::Exhausted(Box::new(record))
    }

    /// Run the next page of `query` under the narrower of `profile` and the
    /// remaining budget.
    ///
    /// # Errors
    ///
    /// [`BudgetedError::InvalidBudget`], the query's own
    /// [`BudgetedError::Query`] refusal, or [`BudgetedError::Exhausted`]
    /// with the journaled record.
    pub fn run_page(
        &mut self,
        query: &Query,
        source: &dyn TriplePatternSource,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        clock: &mut dyn FnMut() -> u64,
        journal: &mut ExhaustionJournal,
    ) -> Result<QueryPage, BudgetedError> {
        if !self.budget.is_valid() {
            return Err(BudgetedError::InvalidBudget);
        }
        if let Some(record) = self.exhausted {
            return Err(BudgetedError::Exhausted(Box::new(record)));
        }
        let start = clock();
        let budget = self.budget;
        if self.pages >= budget.max_pages {
            return Err(self.exhaust(
                journal,
                query,
                BudgetDimension::Pages,
                u64::from(budget.max_pages),
                u64::from(self.pages),
                start,
            ));
        }
        let rows_left = u64::from(budget.max_rows).saturating_sub(self.rows);
        if rows_left == 0 {
            return Err(self.exhaust(
                journal,
                query,
                BudgetDimension::Rows,
                u64::from(budget.max_rows),
                self.rows,
                start,
            ));
        }
        let scanned_left = budget.max_scanned.saturating_sub(self.scanned);
        if scanned_left == 0 {
            return Err(self.exhaust(
                journal,
                query,
                BudgetDimension::Scanned,
                budget.max_scanned,
                self.scanned,
                start,
            ));
        }

        let row_ceiling = profile
            .row_ceiling
            .min(u32::try_from(rows_left).unwrap_or(u32::MAX));
        let narrowed = Profile {
            page_default: profile.page_default.min(row_ceiling),
            row_ceiling,
            max_steps: profile.max_steps.min(scanned_left),
        };
        let mut page_query = query.clone();
        page_query.limit = Some(
            query
                .limit
                .unwrap_or(narrowed.page_default)
                .min(row_ceiling),
        );

        let result = run_with_source(&page_query, source, policy, &narrowed);
        let end = clock();
        self.elapsed_ms = self.elapsed_ms.saturating_add(end.saturating_sub(start));
        match result {
            Err(QueryError::BudgetExceeded { scanned }) => {
                self.scanned = self.scanned.saturating_add(scanned);
                let limit = budget.max_scanned.min(profile.max_steps);
                Err(self.exhaust(
                    journal,
                    query,
                    BudgetDimension::Scanned,
                    limit,
                    self.scanned,
                    end,
                ))
            }
            Err(error) => Err(BudgetedError::Query(error)),
            Ok(page) => {
                self.scanned = self.scanned.saturating_add(page.cost.scanned);
                self.rows = self.rows.saturating_add(u64::from(page.cost.returned));
                self.pages += 1;
                if self.elapsed_ms > budget.max_elapsed_ms {
                    return Err(self.exhaust(
                        journal,
                        query,
                        BudgetDimension::Elapsed,
                        budget.max_elapsed_ms,
                        self.elapsed_ms,
                        end,
                    ));
                }
                Ok(page)
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::graph::query::{
        DisclosureProfile, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    };
    use crate::graph::term::{Term, Triple};
    use crate::id_shape::{ContentId, HashProfile};
    use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

    struct ReadAll;

    impl GraphReadPolicy for ReadAll {
        fn may_read(&self, _graph: &LogicalGraphId) -> bool {
            true
        }

        fn disclosure_profile(&self) -> DisclosureProfile {
            DisclosureProfile::LowDisclosure
        }
    }

    fn term(text: &str) -> Term {
        Term::Typed {
            type_tag: 1,
            bytes: text.as_bytes().to_vec(),
        }
    }

    fn snapshot() -> Snapshot {
        let graph = LogicalGraphId::new([7; 32]);
        Snapshot::new(
            (0..64_u32)
                .map(|index| StoredAssertion {
                    record: EnvelopeId::from_content_id(
                        ContentId::of_bytes(HashProfile::RawBlake3_256, &index.to_le_bytes())
                            .unwrap(),
                    ),
                    index: 0,
                    graph,
                    triple: Triple {
                        subject: term(&format!("s{}", index % 2)),
                        predicate: term("p"),
                        object: term(&format!("o{index}")),
                    },
                    source_record: None,
                })
                .collect(),
        )
    }

    fn query(limit: Option<u32>) -> Query {
        Query {
            patterns: vec![TriplePattern {
                subject: Some(TermPattern::Exact(term("s1"))),
                ..TriplePattern::default()
            }],
            projection: Vec::new(),
            limit,
            cursor: None,
        }
    }

    const ROOMY: QueryBudget = QueryBudget {
        max_scanned: 10_000,
        max_rows: 1_000,
        max_pages: 100,
        max_elapsed_ms: 1_000,
    };

    fn still() -> impl FnMut() -> u64 {
        || 5
    }

    #[test]
    fn a_roomy_budget_runs_the_query_and_counts_its_use() {
        let source = snapshot();
        let mut journal = ExhaustionJournal::new();
        let mut session = BudgetedSession::new([1; 32], ROOMY);
        let page = session
            .run_page(
                &query(None),
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal,
            )
            .unwrap();
        assert_eq!(page.rows.len(), 32);
        let (scanned, rows, pages, _) = session.used();
        assert_eq!((rows, pages), (32, 1));
        assert!(scanned >= 32);
        assert_eq!(journal.appended(), 0);
    }

    #[test]
    fn the_row_budget_caps_fan_out_across_pages_and_is_journaled() {
        let source = snapshot();
        let mut journal = ExhaustionJournal::new();
        let budget = QueryBudget {
            max_rows: 10,
            ..ROOMY
        };
        let mut session = BudgetedSession::new([1; 32], budget);
        let mut next = query(Some(6));
        let first = session
            .run_page(
                &next,
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal,
            )
            .unwrap();
        assert_eq!(first.rows.len(), 6);
        next.cursor = first.next_cursor;
        let second = session
            .run_page(
                &next,
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal,
            )
            .unwrap();
        assert_eq!(second.rows.len(), 4, "only 4 of the 10 rows were left");
        next.cursor = second.next_cursor;
        let Err(BudgetedError::Exhausted(record)) = session.run_page(
            &next,
            &source,
            &ReadAll,
            &Profile::INITIAL,
            &mut still(),
            &mut journal,
        ) else {
            panic!("the row budget is spent");
        };
        assert_eq!(record.dimension, BudgetDimension::Rows);
        assert_eq!((record.limit, record.used), (10, 10));
        assert_eq!(record.capability, [1; 32]);
        assert_eq!(record.query, next.digest());

        // Retrying returns the same record and journals nothing new.
        assert_eq!(
            session.run_page(
                &next,
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal
            ),
            Err(BudgetedError::Exhausted(record))
        );
        assert_eq!(journal.appended(), 1);
    }

    #[test]
    fn the_scan_budget_stops_the_evaluator_at_the_declared_limit() {
        let source = snapshot();
        let mut journal = ExhaustionJournal::new();
        let budget = QueryBudget {
            max_scanned: 3,
            ..ROOMY
        };
        let mut session = BudgetedSession::new([2; 32], budget);
        let Err(BudgetedError::Exhausted(record)) = session.run_page(
            &query(None),
            &source,
            &ReadAll,
            &Profile::INITIAL,
            &mut still(),
            &mut journal,
        ) else {
            panic!("three steps cannot find 32 rows");
        };
        assert_eq!(record.dimension, BudgetDimension::Scanned);
        assert_eq!(record.limit, 3);
        assert!(record.used > 3);
    }

    #[test]
    fn pages_and_elapsed_time_are_bounded() {
        let source = snapshot();
        let mut journal = ExhaustionJournal::new();
        let one_page = QueryBudget {
            max_pages: 1,
            ..ROOMY
        };
        let mut session = BudgetedSession::new([3; 32], one_page);
        let mut next = query(Some(4));
        let page = session
            .run_page(
                &next,
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal,
            )
            .unwrap();
        next.cursor = page.next_cursor;
        assert!(matches!(
            session.run_page(
                &next,
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal
            ),
            Err(BudgetedError::Exhausted(record)) if record.dimension == BudgetDimension::Pages
        ));

        let quick = QueryBudget {
            max_elapsed_ms: 10,
            ..ROOMY
        };
        let mut slow_session = BudgetedSession::new([4; 32], quick);
        let mut now = 0_u64;
        let mut slow_clock = move || {
            now += 25;
            now
        };
        let Err(BudgetedError::Exhausted(record)) = slow_session.run_page(
            &query(None),
            &source,
            &ReadAll,
            &Profile::INITIAL,
            &mut slow_clock,
            &mut journal,
        ) else {
            panic!("a page that took 25 ms is withheld under a 10 ms budget");
        };
        assert_eq!(record.dimension, BudgetDimension::Elapsed);
        assert_eq!((record.limit, record.used), (10, 25));
        assert_eq!(record.seq, 1);
        assert!(journal.verify_chain());
    }

    #[test]
    fn the_journal_is_chained_bounded_and_detects_tampering() {
        let mut journal = ExhaustionJournal::new();
        for index in 0..(MAX_JOURNAL_RECORDS + 3) {
            let at = u64::try_from(index).unwrap();
            journal.append([0; 32], [1; 32], BudgetDimension::Rows, 1, 1, at);
        }
        assert_eq!(journal.records().count(), MAX_JOURNAL_RECORDS);
        assert_eq!(
            journal.appended(),
            u64::try_from(MAX_JOURNAL_RECORDS + 3).unwrap()
        );
        assert!(journal.verify_chain());

        let mut tampered = journal.clone();
        tampered.records[5].used = 99;
        assert!(!tampered.verify_chain());
        let mut dropped = journal;
        dropped.records.remove(5);
        assert!(!dropped.verify_chain());
    }

    #[test]
    fn a_budget_that_allows_nothing_is_refused() {
        let source = snapshot();
        let mut journal = ExhaustionJournal::new();
        let mut session = BudgetedSession::new(
            [5; 32],
            QueryBudget {
                max_pages: 0,
                ..ROOMY
            },
        );
        assert_eq!(
            session.run_page(
                &query(None),
                &source,
                &ReadAll,
                &Profile::INITIAL,
                &mut still(),
                &mut journal
            ),
            Err(BudgetedError::InvalidBudget)
        );
        assert_eq!(journal.appended(), 0);
    }
}
