//! Additive property-based audit test suite for `id_store::search`.
//!
//! Covers `search`, `search_terms`, `search_store`, and `search_store_terms`:
//! - `search_store` parity with `search` and `tag_claims` error propagation
//! - `search_store_terms` skipping `event_by_id` when no `Term::SubjectKind` is present
//! - `search_store_terms` halting further `event_by_id` calls after the first error
//! - `subject_kind` memoization across duplicate/conflicting `Term::SubjectKind` terms
//! - claim-term vs kind-only claim collection semantics and canonical ordering
//! - `ValueMatch` partitioning (`Any` vs `Bare` + `Exact`) and NUL-byte field isolation
//!
//! Refs #4405, #800, #183

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use id_core::waiting::AuthorKey;
use id_store::chain::Event;
use id_store::event_types::{BlockKind, Chain, Ingest, StoreError};
use id_store::range::{Id as RangeId, Key as RangeKey};
use id_store::search::{
    Hit, Term, ValueMatch, search, search_store, search_store_terms, search_terms,
};
use id_store::store_traits::EventStoreBackend;
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::{Hash, SeqNum};
use proptest::prelude::*;

#[derive(Debug)]
struct SearchMockBackend {
    claims: Vec<Claim>,
    fail_tag_claims: bool,
    fail_event_by_id: AtomicBool,
    event_by_id_calls: AtomicUsize,
}

impl SearchMockBackend {
    fn new(claims: Vec<Claim>, fail_tag_claims: bool, fail_event_by_id: bool) -> Self {
        Self {
            claims,
            fail_tag_claims,
            fail_event_by_id: AtomicBool::new(fail_event_by_id),
            event_by_id_calls: AtomicUsize::new(0),
        }
    }

    fn event_by_id_calls(&self) -> usize {
        self.event_by_id_calls.load(Ordering::SeqCst)
    }
}

impl EventStoreBackend for SearchMockBackend {
    fn ingest_with_body(
        &mut self,
        _bytes: &[u8],
        _body: Option<&[u8]>,
        _now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        Err(StoreError::InUse)
    }

    fn ingest_batch(
        &mut self,
        _batch: &[Vec<u8>],
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Err(StoreError::InUse)
    }

    fn ingest_events(
        &mut self,
        _events: Vec<Event>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Err(StoreError::InUse)
    }

    fn ingest_events_with_bodies(
        &mut self,
        _events: Vec<(Event, Option<Vec<u8>>)>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Err(StoreError::InUse)
    }

    fn stored_body(&self, _id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(Vec::new())
    }

    fn sync_bytes(&self, _id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        Ok(())
    }

    fn event(&self, _author: &AuthorKey, _seq: SeqNum) -> Result<Option<Event>, StoreError> {
        Ok(None)
    }

    fn applied_events(
        &self,
        _author: &AuthorKey,
        _after: Option<SeqNum>,
        _until: Option<SeqNum>,
        _limit: usize,
    ) -> Result<Vec<Event>, StoreError> {
        Ok(Vec::new())
    }

    fn group_members(&self, _group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        Ok(Vec::new())
    }

    fn chain(&self, _author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        Ok(None)
    }

    fn is_blocked_at(
        &self,
        _kind: BlockKind,
        _value: &[u8],
        _now_ms: u64,
    ) -> Result<bool, StoreError> {
        Ok(false)
    }

    fn tag_claims(&self) -> Result<Vec<Claim>, StoreError> {
        if self.fail_tag_claims {
            return Err(StoreError::InUse);
        }
        Ok(self.claims.clone())
    }

    fn event_by_id(&self, _id: &Hash) -> Result<Option<Event>, StoreError> {
        self.event_by_id_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_event_by_id.load(Ordering::SeqCst) {
            return Err(StoreError::InUse);
        }
        Ok(None)
    }
}

#[derive(Clone, Debug)]
struct ClaimSpec {
    id_seed: u64,
    author_tag: u8,
    subject_tag: u8,
    name: String,
    value: Option<String>,
    shared: bool,
}

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("topic".to_owned()),
        Just("city".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
        Just("".to_owned()),
        Just("role".to_owned()),
    ]
}

fn value_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some("rust".to_owned())),
        Just(Some("a".to_owned())),
        Just(Some("a\0b".to_owned())),
        Just(Some("".to_owned())),
        Just(Some("city".to_owned())),
    ]
}

fn claim_specs_strategy() -> impl Strategy<Value = Vec<ClaimSpec>> {
    prop::collection::vec(
        (
            any::<u64>(),
            0u8..4u8,
            0u8..5u8,
            name_strategy(),
            value_strategy(),
            any::<bool>(),
        ),
        0..18,
    )
    .prop_map(|items| {
        items
            .into_iter()
            .enumerate()
            .map(
                |(idx, (salt, author_tag, subject_tag, name, value, shared))| ClaimSpec {
                    id_seed: salt.wrapping_add(u64::try_from(idx).unwrap_or(0)),
                    author_tag,
                    subject_tag,
                    name,
                    value,
                    shared,
                },
            )
            .collect()
    })
}

fn build_unique_claims(specs: &[ClaimSpec]) -> Vec<Claim> {
    let mut seen_ids = BTreeSet::new();
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        let id = Hash::digest(&spec.id_seed.to_le_bytes());
        if !seen_ids.insert(*id.as_bytes()) {
            continue;
        }
        let subject = Hash::digest(&[0x53u8, spec.subject_tag]);
        let author = [spec.author_tag; 32];
        let scope = if spec.shared {
            TagScope::Shared
        } else {
            TagScope::Local
        };
        out.push(Claim {
            id,
            author,
            subject,
            name: spec.name.clone(),
            value: spec.value.clone(),
            scope,
        });
    }
    out
}

fn assert_canonical_order(hits: &[Hit]) {
    for pair in hits.windows(2) {
        if let (Some(left), Some(right)) = (pair.first(), pair.get(1)) {
            assert!(left.subject.as_bytes() < right.subject.as_bytes());
        }
    }
    for hit in hits {
        for pair in hit.claims.windows(2) {
            if let (Some(left), Some(right)) = (pair.first(), pair.get(1)) {
                assert!(left.id.as_bytes() < right.id.as_bytes());
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn search_store_matches_search_and_propagates_tag_claims_error(
        specs in claim_specs_strategy(),
        name in name_strategy(),
        mode in 0u8..3u8,
        exact_val in prop_oneof![
            Just("rust".to_owned()),
            Just("a".to_owned()),
            Just("a\0b".to_owned()),
            Just("".to_owned()),
        ],
    ) {
        let claims = build_unique_claims(&specs);
        let value = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact(exact_val.as_str()),
        };

        let ok_store = SearchMockBackend::new(claims.clone(), false, true);
        let via_store = search_store(&ok_store, &name, value);
        prop_assert!(via_store.is_ok());
        if let Ok(hits) = via_store {
            let direct = search(&claims, &name, value);
            assert_canonical_order(&hits);
            prop_assert_eq!(hits, direct);
        }

        let err_store = SearchMockBackend::new(claims, true, false);
        let err_res = search_store(&err_store, &name, value);
        prop_assert!(matches!(err_res, Err(StoreError::InUse)));
    }

    #[test]
    fn search_store_terms_skips_event_by_id_without_kind_term(
        specs in claim_specs_strategy(),
        name in name_strategy(),
        author_tag in 0u8..4u8,
        include_name in any::<bool>(),
        include_author in any::<bool>(),
    ) {
        let claims = build_unique_claims(&specs);
        let mut terms = Vec::new();
        if include_name {
            terms.push(Term::Name {
                name: &name,
                value: ValueMatch::Any,
            });
        }
        if include_author {
            terms.push(Term::Author([author_tag; 32]));
        }

        let store = SearchMockBackend::new(claims.clone(), false, true);
        let result = search_store_terms(&store, &terms);
        prop_assert!(result.is_ok());
        prop_assert_eq!(store.event_by_id_calls(), 0);
        if let Ok(hits) = result {
            assert_canonical_order(&hits);
            prop_assert_eq!(hits, search_terms(&claims, &terms, |_| None));
        }
    }

    #[test]
    fn search_store_terms_stops_after_first_event_by_id_error(
        specs in claim_specs_strategy(),
        kind in prop_oneof![Just("document.put"), Just("note.put")],
    ) {
        let claims = build_unique_claims(&specs);
        let distinct_subjects: BTreeSet<[u8; 32]> = claims
            .iter()
            .map(|c| *c.subject.as_bytes())
            .collect();
        let store = SearchMockBackend::new(claims, false, true);
        let result = search_store_terms(&store, &[Term::SubjectKind(kind)]);

        if distinct_subjects.is_empty() {
            prop_assert!(matches!(result, Ok(ref hits) if hits.is_empty()));
            prop_assert_eq!(store.event_by_id_calls(), 0);
        } else {
            prop_assert!(matches!(result, Err(StoreError::InUse)));
            prop_assert_eq!(store.event_by_id_calls(), 1);
        }
    }

    #[test]
    fn search_terms_memoizes_subject_kind_across_multiple_kind_terms(
        specs in claim_specs_strategy(),
        kind_a in prop_oneof![Just("document.put"), Just("note.put"), Just("chat.msg")],
        kind_b in prop_oneof![Just("document.put"), Just("note.put"), Just("chat.msg")],
    ) {
        let claims = build_unique_claims(&specs);
        let distinct_subjects: BTreeSet<[u8; 32]> = claims
            .iter()
            .map(|c| *c.subject.as_bytes())
            .collect();

        let call_counts: std::cell::RefCell<BTreeMap<[u8; 32], usize>> =
            std::cell::RefCell::new(BTreeMap::new());
        let terms = [Term::SubjectKind(kind_a), Term::SubjectKind(kind_b)];
        let hits = search_terms(&claims, &terms, |subject| {
            *call_counts.borrow_mut().entry(*subject.as_bytes()).or_insert(0) += 1;
            let first = subject.as_bytes().first().copied().unwrap_or(0);
            if first % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("note.put".to_owned())
            }
        });

        assert_canonical_order(&hits);
        for count in call_counts.borrow().values() {
            prop_assert_eq!(*count, 1);
        }
        prop_assert_eq!(call_counts.borrow().len(), distinct_subjects.len());
        if kind_a != kind_b {
            prop_assert!(hits.is_empty());
        }
    }

    #[test]
    fn search_terms_mixed_name_author_and_kind_collects_only_claim_term_matches(
        specs in claim_specs_strategy(),
        name in name_strategy(),
        author_tag in 0u8..4u8,
    ) {
        let claims = build_unique_claims(&specs);
        let author = [author_tag; 32];
        let terms = [
            Term::Name {
                name: &name,
                value: ValueMatch::Any,
            },
            Term::Author(author),
            Term::SubjectKind("document.put"),
        ];
        let hits = search_terms(&claims, &terms, |subject| {
            let b = subject.as_bytes().first().copied().unwrap_or(0);
            if b % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("note.put".to_owned())
            }
        });

        assert_canonical_order(&hits);
        for hit in &hits {
            let has_name = hit.claims.iter().any(|c| c.name == name);
            let has_author = hit.claims.iter().any(|c| c.author == author);
            prop_assert!(has_name && has_author);
            for claim in &hit.claims {
                prop_assert!(claim.name == name || claim.author == author);
            }
        }

        let kind_only = search_terms(&claims, &[Term::SubjectKind("document.put")], |subject| {
            let b = subject.as_bytes().first().copied().unwrap_or(0);
            if b % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("note.put".to_owned())
            }
        });
        assert_canonical_order(&kind_only);
        for hit in &kind_only {
            let expected_count = claims.iter().filter(|c| c.subject == hit.subject).count();
            prop_assert_eq!(hit.claims.len(), expected_count);
        }
    }

    #[test]
    fn search_value_match_partition_and_nul_field_isolation(
        specs in claim_specs_strategy(),
        name in name_strategy(),
    ) {
        let claims = build_unique_claims(&specs);
        let any_hits = search(&claims, &name, ValueMatch::Any);
        let bare_hits = search(&claims, &name, ValueMatch::Bare);
        assert_canonical_order(&any_hits);
        assert_canonical_order(&bare_hits);

        let mut distinct_values = BTreeSet::new();
        for claim in &claims {
            if claim.name == name {
                if let Some(ref val) = claim.value {
                    distinct_values.insert(val.clone());
                }
            }
        }

        let mut reconstructed: BTreeSet<[u8; 32]> = BTreeSet::new();
        for hit in &bare_hits {
            for claim in &hit.claims {
                prop_assert!(claim.name == name && claim.value.is_none());
                reconstructed.insert(*claim.id.as_bytes());
            }
        }
        for val in &distinct_values {
            let exact_hits = search(&claims, &name, ValueMatch::Exact(val.as_str()));
            assert_canonical_order(&exact_hits);
            for hit in &exact_hits {
                for claim in &hit.claims {
                    prop_assert!(claim.name == name && claim.value.as_deref() == Some(val.as_str()));
                    reconstructed.insert(*claim.id.as_bytes());
                }
            }
        }

        let any_claim_ids: BTreeSet<[u8; 32]> = any_hits
            .iter()
            .flat_map(|h| h.claims.iter().map(|c| *c.id.as_bytes()))
            .collect();
        prop_assert_eq!(any_claim_ids, reconstructed);

        // NUL-byte field isolation: "a" must never match "a\0b".
        let a_hits = search(&claims, "a", ValueMatch::Exact("a"));
        for hit in &a_hits {
            for claim in &hit.claims {
                prop_assert_eq!(claim.name.as_str(), "a");
                prop_assert_eq!(claim.value.as_deref(), Some("a"));
            }
        }
    }
}
