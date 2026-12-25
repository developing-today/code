//! An audit of the graph reads made under a delegated grant (IDEA-0502, refs #22904).
//!
//! A grant or query capability lets its holder read part of someone else's graph. The grantor,
//! and later a user surface, needs to see what was actually read with it: which lookups, against
//! which host's store, and at which journal positions. This module keeps that record:
//!
//! - **One entry per lookup.** A [`ReadEntry`] names the grant, its holder, the host, the
//!   `(subject, predicate)` pair looked up, the journal sequence the store reflected, and whether
//!   the lookup answered (with how many objects) or failed.
//! - **Recorded where the read happens.** [`AuditedSource`] wraps any
//!   [`PathSource`](super::path_set::PathSource) and records every lookup it serves, so a
//!   [`resolve`](super::path_set::resolve) under a grant is audited with no change to the read
//!   path. `resolve` already looks each distinct pair up once per request, so the audit records
//!   distinct lookups, not fan-out branches.
//! - **Bounded, and honest when full.** [`ReadAudit`] keeps at most its capacity of entries. When
//!   it is full the oldest entry goes and [`ReadAudit::evicted`] counts it, so a report never
//!   passes off a truncated record as complete.
//! - **Enumerable by grant and holder.** [`ReadAudit::exercised`] groups a grant's entries by
//!   host and pair, with the journal positions each was read at, which is the question the
//!   grantor asks: what did this grant actually read?

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};

use super::path_set::PathSource;
use super::term::Term;

/// The default number of entries an audit keeps.
pub const DEFAULT_CAPACITY: usize = 4096;

/// How one audited lookup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadResult {
    /// The store answered with this many objects.
    Answered(usize),
    /// The store could not answer.
    Failed,
}

/// One lookup made under a grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadEntry {
    /// The grant or query capability the read was made under.
    pub grant: [u8; 32],
    /// The account that held the grant.
    pub holder: [u8; 32],
    /// The host whose store answered.
    pub host: String,
    /// The subject looked up.
    pub subject: Term,
    /// The predicate looked up.
    pub predicate: Term,
    /// The journal sequence the store reflected.
    pub journal_seq: u64,
    /// How the lookup ended.
    pub result: ReadResult,
}

/// What one grant read at one host for one `(subject, predicate)` pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercised {
    /// The host whose store answered.
    pub host: String,
    /// The subject looked up.
    pub subject: Term,
    /// The predicate looked up.
    pub predicate: Term,
    /// How many lookups of the pair were recorded.
    pub reads: usize,
    /// How many of those lookups failed.
    pub failed: usize,
    /// The journal sequences the pair was read at.
    pub positions: BTreeSet<u64>,
}

/// A bounded record of delegated graph reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadAudit {
    entries: VecDeque<ReadEntry>,
    capacity: usize,
    evicted: u64,
}

impl Default for ReadAudit {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }
}

impl ReadAudit {
    /// An empty audit that keeps at most `capacity` entries (at least one).
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            entries: VecDeque::with_capacity(capacity.min(DEFAULT_CAPACITY)),
            capacity,
            evicted: 0,
        }
    }

    /// Records one lookup. When the audit is full, the oldest entry is evicted and counted.
    pub fn record(&mut self, entry: ReadEntry) {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
            self.evicted += 1;
        }
        self.entries.push_back(entry);
    }

    /// Every entry kept, oldest first.
    pub fn entries(&self) -> impl Iterator<Item = &ReadEntry> {
        self.entries.iter()
    }

    /// How many entries are kept.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entries are kept.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many entries were evicted because the audit was full. A report built from an audit
    /// with evictions is incomplete, and should say so.
    pub const fn evicted(&self) -> u64 {
        self.evicted
    }

    /// The entries made under `grant`, oldest first.
    pub fn for_grant<'a>(&'a self, grant: &'a [u8; 32]) -> impl Iterator<Item = &'a ReadEntry> {
        self.entries
            .iter()
            .filter(move |entry| &entry.grant == grant)
    }

    /// The entries made by `holder`, under any grant, oldest first.
    pub fn for_holder<'a>(&'a self, holder: &'a [u8; 32]) -> impl Iterator<Item = &'a ReadEntry> {
        self.entries
            .iter()
            .filter(move |entry| &entry.holder == holder)
    }

    /// What `grant` read, grouped by host and pair, in the order each group was first read.
    pub fn exercised(&self, grant: &[u8; 32]) -> Vec<Exercised> {
        let mut groups: Vec<Exercised> = Vec::new();
        for entry in self.for_grant(grant) {
            let index = groups.iter().position(|group| {
                group.host == entry.host
                    && group.subject == entry.subject
                    && group.predicate == entry.predicate
            });
            let group = if let Some(index) = index {
                &mut groups[index]
            } else {
                groups.push(Exercised {
                    host: entry.host.clone(),
                    subject: entry.subject.clone(),
                    predicate: entry.predicate.clone(),
                    reads: 0,
                    failed: 0,
                    positions: BTreeSet::new(),
                });
                let last = groups.len() - 1;
                &mut groups[last]
            };
            group.reads += 1;
            if entry.result == ReadResult::Failed {
                group.failed += 1;
            }
            group.positions.insert(entry.journal_seq);
        }
        groups
    }

    /// Drops every entry made under `grant`, for example once a revoked grant's record has been
    /// reported. Returns how many were dropped. Evictions are not changed.
    pub fn forget_grant(&mut self, grant: &[u8; 32]) -> usize {
        let before = self.entries.len();
        self.entries.retain(|entry| &entry.grant != grant);
        before - self.entries.len()
    }
}

/// A [`PathSource`] that records every lookup it serves in a [`ReadAudit`].
#[derive(Debug)]
pub struct AuditedSource<'a, S> {
    inner: &'a S,
    grant: [u8; 32],
    holder: [u8; 32],
    host: String,
    audit: RefCell<&'a mut ReadAudit>,
}

impl<'a, S: PathSource> AuditedSource<'a, S> {
    /// Wraps `inner` so that reads by `holder` under `grant` at `host` go into `audit`.
    pub fn new(
        inner: &'a S,
        grant: [u8; 32],
        holder: [u8; 32],
        host: impl Into<String>,
        audit: &'a mut ReadAudit,
    ) -> Self {
        Self {
            inner,
            grant,
            holder,
            host: host.into(),
            audit: RefCell::new(audit),
        }
    }
}

impl<S: PathSource> PathSource for AuditedSource<'_, S> {
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
        let answer = self.inner.objects(subject, predicate);
        let result = match &answer {
            Ok(objects) => ReadResult::Answered(objects.len()),
            Err(_) => ReadResult::Failed,
        };
        self.audit.borrow_mut().record(ReadEntry {
            grant: self.grant,
            holder: self.holder,
            host: self.host.clone(),
            subject: subject.clone(),
            predicate: predicate.clone(),
            journal_seq: self.inner.journal_seq(),
            result,
        });
        answer
    }

    fn journal_seq(&self) -> u64 {
        self.inner.journal_seq()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::Cell;

    use super::super::path_set::{GraphPath, PathSetRequest, resolve};
    use super::*;

    const GRANT: [u8; 32] = [7; 32];
    const OTHER_GRANT: [u8; 32] = [8; 32];
    const HOLDER: [u8; 32] = [1; 32];

    fn t(text: &str) -> Term {
        Term::Typed {
            type_tag: 1,
            bytes: text.as_bytes().to_vec(),
        }
    }

    struct Store {
        triples: Vec<(Term, Term, Term)>,
        broken: Option<Term>,
        seq: Cell<u64>,
    }

    impl Store {
        fn new(seq: u64) -> Self {
            Self {
                triples: [
                    ("alice", "follows", "bob"),
                    ("alice", "follows", "carol"),
                    ("bob", "follows", "carol"),
                    ("carol", "name", "Carol"),
                ]
                .iter()
                .map(|(s, p, o)| (t(s), t(p), t(o)))
                .collect(),
                broken: None,
                seq: Cell::new(seq),
            }
        }
    }

    impl PathSource for Store {
        fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
            if self.broken.as_ref() == Some(subject) {
                return Err("store offline".to_owned());
            }
            Ok(self
                .triples
                .iter()
                .filter(|(s, p, _)| s == subject && p == predicate)
                .map(|(_, _, o)| o.clone())
                .collect())
        }

        fn journal_seq(&self) -> u64 {
            self.seq.get()
        }
    }

    fn request() -> PathSetRequest {
        PathSetRequest::new(vec![
            GraphPath {
                start: t("alice"),
                hops: vec![t("follows"), t("name")],
            },
            GraphPath {
                start: t("alice"),
                hops: vec![t("follows")],
            },
        ])
        .unwrap()
    }

    fn entry(grant: [u8; 32], seq: u64) -> ReadEntry {
        ReadEntry {
            grant,
            holder: HOLDER,
            host: "host-a".to_owned(),
            subject: t("alice"),
            predicate: t("follows"),
            journal_seq: seq,
            result: ReadResult::Answered(1),
        }
    }

    #[test]
    fn an_audited_resolve_records_each_distinct_lookup_and_answers_the_same() {
        let store = Store::new(41);
        let plain = resolve(&request(), &store);
        let mut audit = ReadAudit::default();
        let audited = {
            let source = AuditedSource::new(&store, GRANT, HOLDER, "host-a", &mut audit);
            resolve(&request(), &source)
        };
        assert_eq!(audited, plain, "auditing changes no answer");
        assert_eq!(audit.len(), plain.lookups);
        assert!(
            audit
                .entries()
                .all(|e| e.journal_seq == 41 && e.host == "host-a")
        );
        let follows = audit
            .entries()
            .find(|e| e.subject == t("alice") && e.predicate == t("follows"))
            .unwrap();
        assert_eq!(follows.result, ReadResult::Answered(2));
    }

    #[test]
    fn a_failed_lookup_is_recorded_as_failed() {
        let mut store = Store::new(3);
        store.broken = Some(t("alice"));
        let mut audit = ReadAudit::default();
        {
            let source = AuditedSource::new(&store, GRANT, HOLDER, "host-a", &mut audit);
            let _ = resolve(&request(), &source);
        }
        let exercised = audit.exercised(&GRANT);
        assert_eq!(exercised.len(), 1);
        assert_eq!(exercised[0].failed, 1);
        assert_eq!(exercised[0].reads, 1);
    }

    #[test]
    fn exercised_groups_by_host_and_pair_with_every_position() {
        let store = Store::new(10);
        let mut audit = ReadAudit::default();
        for (seq, host) in [(10, "host-a"), (12, "host-a"), (12, "host-b")] {
            store.seq.set(seq);
            let source = AuditedSource::new(&store, GRANT, HOLDER, host, &mut audit);
            source.objects(&t("alice"), &t("follows")).unwrap();
        }
        audit.record(entry(OTHER_GRANT, 99));
        let exercised = audit.exercised(&GRANT);
        assert_eq!(exercised.len(), 2);
        assert_eq!(exercised[0].host, "host-a");
        assert_eq!(exercised[0].reads, 2);
        assert_eq!(exercised[0].positions, BTreeSet::from([10, 12]));
        assert_eq!(exercised[1].host, "host-b");
        assert_eq!(exercised[1].positions, BTreeSet::from([12]));
        assert_eq!(audit.for_grant(&OTHER_GRANT).count(), 1);
        assert_eq!(audit.for_holder(&HOLDER).count(), 4);
        assert_eq!(audit.for_holder(&[9; 32]).count(), 0);
    }

    #[test]
    fn a_full_audit_evicts_the_oldest_and_counts_it() {
        let mut audit = ReadAudit::with_capacity(2);
        for seq in 0..5 {
            audit.record(entry(GRANT, seq));
        }
        assert_eq!(audit.len(), 2);
        assert_eq!(audit.evicted(), 3);
        let kept: Vec<u64> = audit.entries().map(|e| e.journal_seq).collect();
        assert_eq!(kept, vec![3, 4]);
        assert_eq!(ReadAudit::with_capacity(0).capacity, 1);
    }

    #[test]
    fn forgetting_a_grant_drops_only_its_entries() {
        let mut audit = ReadAudit::default();
        audit.record(entry(GRANT, 1));
        audit.record(entry(OTHER_GRANT, 2));
        audit.record(entry(GRANT, 3));
        assert_eq!(audit.forget_grant(&GRANT), 2);
        assert_eq!(audit.len(), 1);
        assert_eq!(audit.exercised(&GRANT), Vec::new());
        assert_eq!(audit.evicted(), 0);
    }
}
