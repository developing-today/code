//! Cross-module property-based tests spanning `documents`, `tag_claims`, `tag_index`,
//! and `search` in `id-store` (`Refs #4405`).
//!
//! Validates end-to-end storage and query invariants across the four modules:
//! - `DocumentRef` content verification, `blob_hash` parity, JSON round-trip, and kind disjointness
//! - Boundary and NFC validation across `DocumentRef::check` and `tag_claims::check_op`
//! - Exact agreement between `live_claims` and `compacted_claims` on DAGs, duplicate IDs, and cycles
//! - 3-way `TagIndex` (`alpha` / `omega` / `by_author`) projection parity and null-byte isolation
//! - Multi-term `search` / `search_terms` AND algebra, `SubjectKind` memoization, and order invariance
//! - `LocalClaim::id_for` length-prefixed injectivity and `TagScope` parsing/indexing round-trips

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use id_core::waiting::AuthorKey;
use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRecord, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use id_store::search::{Hit, Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{
    Applied, CLEAR_KIND, Claim, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES,
    SET_KIND, TagError, TagOp, TagScope, causal_past, check_op, compacted_claims, is_tag_kind,
    live_claims,
};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn author_from_u8(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn sorted_claim_ids(entries: &[Entry]) -> Vec<[u8; 32]> {
    let mut ids: Vec<[u8; 32]> = entries.iter().map(|e| *e.claim.as_bytes()).collect();
    ids.sort_unstable();
    ids
}

fn filter_claim_ids(claims: &[Claim], pred: impl Fn(&Claim) -> bool) -> Vec<[u8; 32]> {
    let mut ids: Vec<[u8; 32]> = claims
        .iter()
        .filter(|c| pred(c))
        .map(|c| *c.id.as_bytes())
        .collect();
    ids.sort_unstable();
    ids
}

fn arb_ascii_token(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "a".to_owned()))
}

fn arb_media_type() -> impl Strategy<Value = String> {
    (arb_ascii_token(1, 20), arb_ascii_token(1, 20)).prop_map(|(a, b)| format!("{a}/{b}"))
}

fn arb_tag_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("topic".to_owned()),
        Just("status".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
        arb_ascii_token(1, 16),
    ]
}

fn arb_tag_value() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some("a".to_owned())),
        Just(Some("a\0b".to_owned())),
        arb_ascii_token(1, 16).prop_map(Some),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DocumentRef::for_bytes` validates NFC media types, computes exact length and BLAKE3
    /// content hash matching `iroh_blobs::Hash::new`, round-trips through JSON, rejects altered
    /// length (`Size`) and altered bytes (`Hash`), and keeps document/removal kinds disjoint from
    /// tag kinds.
    #[test]
    fn prop_document_ref_verify_content_blob_hash_and_json_roundtrip(
        media_type in arb_media_type(),
        bytes in proptest::collection::vec(any::<u8>(), 0..=256),
        flip_idx in any::<usize>(),
        extra_byte in any::<u8>(),
    ) {
        let doc_res = DocumentRef::for_bytes(&media_type, &bytes);
        prop_assert!(doc_res.is_ok(), "assertion failed");
        let Ok(doc) = doc_res else {
            return Ok(());
        };

        prop_assert!(doc.check().is_ok(), "assertion failed");
        prop_assert!(doc.verify_content(&bytes).is_ok(), "assertion failed");
        prop_assert_eq!(doc.size, u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(doc.blob_hash(), iroh_blobs::Hash::new(&bytes));

        // JSON serde round-trip preserves every field identically.
        let encoded = serde_json::to_string(&doc);
        prop_assert!(encoded.is_ok(), "assertion failed");
        if let Ok(json) = encoded {
            let decoded: Result<DocumentRef, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(doc.clone()));
        }

        // Changing length fails with `DocumentError::Size`.
        let mut longer = bytes.clone();
        longer.push(extra_byte);
        prop_assert_eq!(
            doc.verify_content(&longer),
            Err(DocumentError::Size {
                named: doc.size,
                actual: u64::try_from(longer.len()).unwrap_or(u64::MAX),
            })
        );

        // Flipping a single bit at the same length fails with `DocumentError::Hash`.
        if !bytes.is_empty() {
            let mut mutated = bytes.clone();
            let idx = flip_idx % mutated.len();
            mutated[idx] ^= 0x01;
            prop_assert_eq!(doc.verify_content(&mutated), Err(DocumentError::Hash));
        }

        // Document and removal kinds are mutually exclusive and disjoint from tag kinds.
        prop_assert!(is_document_kind(DOCUMENT_KIND), "assertion failed");
        prop_assert!(!is_removal_kind(DOCUMENT_KIND), "assertion failed");
        prop_assert!(!is_tag_kind(DOCUMENT_KIND), "assertion failed");

        prop_assert!(is_removal_kind(REMOVAL_KIND), "assertion failed");
        prop_assert!(!is_document_kind(REMOVAL_KIND), "assertion failed");
        prop_assert!(!is_tag_kind(REMOVAL_KIND), "assertion failed");

        prop_assert!(is_tag_kind(SET_KIND), "assertion failed");
        prop_assert!(is_tag_kind(CLEAR_KIND), "assertion failed");
        prop_assert!(!is_document_kind(SET_KIND), "assertion failed");
        prop_assert!(!is_removal_kind(CLEAR_KIND), "assertion failed");
    }

    /// Boundary lengths, NFC normalization, duplicate clear claims, and kind mismatches are
    /// enforced consistently across `documents` and `tag_claims`.
    #[test]
    fn prop_document_and_tag_validation_boundaries(
        subject_byte in any::<u8>(),
        valid_media_len in 1..=MAX_MEDIA_TYPE_BYTES,
        valid_name_len in 1..=MAX_NAME_BYTES,
        valid_value_len in 0..=MAX_VALUE_BYTES,
        clear_count in 1..=32usize,
    ) {
        let subject = hash_from_u8(subject_byte);

        // Media type boundaries: 0 and MAX+1 fail; 1..=MAX succeed; NFD fails.
        prop_assert!(matches!(
            DocumentRef::for_bytes("", b"body"),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");
        let ok_media = "m".repeat(valid_media_len);
        prop_assert!(DocumentRef::for_bytes(&ok_media, b"body").is_ok(), "assertion failed");
        let over_media = "m".repeat(MAX_MEDIA_TYPE_BYTES + 1);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&over_media, b"body"),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");
        prop_assert!(matches!(
            DocumentRef::for_bytes("text/e\u{0301}", b"body"),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");

        // TagOp::Set boundaries: name 1..=MAX_NAME_BYTES, value 0..=MAX_VALUE_BYTES, NFC only.
        let ok_set = TagOp::Set {
            subject,
            name: "n".repeat(valid_name_len),
            value: Some("v".repeat(valid_value_len)),
        };
        prop_assert!(check_op(SET_KIND, &ok_set).is_ok(), "assertion failed");

        let empty_name = TagOp::Set {
            subject,
            name: String::new(),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &empty_name), Err(TagError::Field(_))), "assertion failed");

        let over_name = TagOp::Set {
            subject,
            name: "n".repeat(MAX_NAME_BYTES + 1),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_name), Err(TagError::Field(_))), "assertion failed");

        let over_value = TagOp::Set {
            subject,
            name: "ok".to_owned(),
            value: Some("v".repeat(MAX_VALUE_BYTES + 1)),
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_value), Err(TagError::Field(_))), "assertion failed");

        let nfd_value = TagOp::Set {
            subject,
            name: "ok".to_owned(),
            value: Some("cafe\u{0301}".to_owned()),
        };
        prop_assert!(matches!(check_op(SET_KIND, &nfd_value), Err(TagError::Field(_))), "assertion failed");

        // TagOp::Clear boundaries: 0 fails, duplicates fail, >MAX_CLEAR_CLAIMS fails.
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: Vec::new() }),
            Err(TagError::Field(_))
        ), "assertion failed");
        let distinct_claims: Vec<Hash> = (0..clear_count)
            .map(|i| {
                let mut bytes = [0u8; 32];
                let lo = u8::try_from(i % 256).unwrap_or(0);
                let hi = u8::try_from(i / 256).unwrap_or(0);
                bytes[0] = lo;
                bytes[1] = hi;
                Hash::from_bytes(bytes)
            })
            .collect();
        prop_assert!(check_op(CLEAR_KIND, &TagOp::Clear { claims: distinct_claims.clone() }).is_ok(), "assertion failed");

        let dup_clear = TagOp::Clear {
            claims: vec![subject, subject],
        };
        prop_assert!(matches!(check_op(CLEAR_KIND, &dup_clear), Err(TagError::Field(_))), "assertion failed");

        let over_clear: Vec<Hash> = (0..=MAX_CLEAR_CLAIMS)
            .map(|i| {
                let mut bytes = [0u8; 32];
                bytes[0] = u8::try_from(i & 0xff).unwrap_or(0);
                bytes[1] = u8::try_from((i >> 8) & 0xff).unwrap_or(0);
                Hash::from_bytes(bytes)
            })
            .collect();
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: over_clear }),
            Err(TagError::Field(_))
        ), "assertion failed");

        // Kind mismatches between document/removal kinds and tag operations.
        prop_assert!(matches!(
            check_op(DOCUMENT_KIND, &ok_set),
            Err(TagError::KindMismatch { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            check_op(REMOVAL_KIND, &TagOp::Clear { claims: distinct_claims.clone() }),
            Err(TagError::KindMismatch { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &ok_set),
            Err(TagError::KindMismatch { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            check_op(SET_KIND, &TagOp::Clear { claims: distinct_claims }),
            Err(TagError::KindMismatch { .. })
        ), "assertion failed");
    }

    /// `live_claims` and `compacted_claims` produce identical, ID-sorted results over document
    /// subjects for arbitrary parent graphs (including DAGs, duplicate applied IDs, and cycles),
    /// and unseen clears never remove concurrent claims.
    #[test]
    fn prop_live_and_compacted_claims_equivalence_on_document_dags_duplicates_and_cycles(
        doc_payloads in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=32), 1..=4),
        raw_events in proptest::collection::vec(
            (
                1u8..=12u8,
                1u8..=4u8,
                any::<bool>(),
                0usize..4usize,
                arb_tag_name(),
                arb_tag_value(),
                proptest::collection::vec(1u8..=12u8, 0..=3),
                proptest::collection::vec(1u8..=12u8, 0..=3),
            ),
            1..=16,
        ),
    ) {
        let mut docs: Vec<DocumentRecord> = Vec::with_capacity(doc_payloads.len());
        for (idx, payload) in doc_payloads.iter().enumerate() {
            let doc_ref_res = DocumentRef::for_bytes("text/plain", payload);
            prop_assert!(doc_ref_res.is_ok(), "assertion failed");
            let Ok(doc_ref) = doc_ref_res else {
                return Ok(());
            };
            let id_seed = u8::try_from(100 + idx).unwrap_or(100);
            docs.push(DocumentRecord {
                id: hash_from_u8(id_seed),
                author: author_from_u8(id_seed),
                document: doc_ref,
                removal: None,
            });
        }

        let mut applied: Vec<Applied> = Vec::with_capacity(raw_events.len());
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for (id_seed, author_seed, is_clear, doc_idx, name, value, target_ids, parent_ids) in raw_events {
            let id = hash_from_u8(id_seed);
            let author = author_from_u8(author_seed);
            let op = if is_clear {
                TagOp::Clear {
                    claims: target_ids.into_iter().map(hash_from_u8).collect(),
                }
            } else {
                let doc = &docs[doc_idx % docs.len()];
                TagOp::Set {
                    subject: doc.id,
                    name,
                    value,
                }
            };
            applied.push(Applied { id, author, op });
            parents
                .entry(id)
                .or_default()
                .extend(parent_ids.into_iter().map(hash_from_u8));
        }

        let reference = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        prop_assert_eq!(&reference, &compacted);

        // Output is strictly sorted by claim ID bytes and has Shared scope.
        for pair in compacted.windows(2) {
            prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes(), "assertion failed");
        }
        for claim in &compacted {
            prop_assert_eq!(claim.scope, TagScope::Shared);
        }

        // Adding a fresh clear with no parents (empty causal past) cannot remove any live claim.
        let unseen_targets: Vec<Hash> = compacted.iter().map(|c| c.id).collect();
        if !unseen_targets.is_empty() {
            let unseen_clear_id = hash_from_u8(250);
            let mut extended = applied.clone();
            extended.push(Applied {
                id: unseen_clear_id,
                author: author_from_u8(250),
                op: TagOp::Clear {
                    claims: unseen_targets,
                },
            });
            // Confirm causal past of the clear's parents is empty.
            let seen = parents
                .get(&unseen_clear_id)
                .map(|p| causal_past(p, &parents))
                .unwrap_or_default();
            prop_assert!(seen.is_empty(), "assertion failed");
            prop_assert_eq!(live_claims(&extended, &parents), reference.clone());
            prop_assert_eq!(compacted_claims(&extended, &parents), reference);
        }
    }

    /// `TagIndex` matches brute-force filtering across all 10 `alpha`, `omega`, and `by_author`
    /// projections on folded shared and local claims, and preserves null-byte and bare-vs-empty
    /// isolation.
    #[test]
    fn prop_tag_index_three_way_projection_parity_and_null_byte_isolation(
        raw_claims in proptest::collection::vec(
            (
                1u8..=4u8,
                1u8..=4u8,
                arb_tag_name(),
                arb_tag_value(),
                any::<bool>(),
            ),
            0..=20,
        ),
        probe_subject in 1u8..=5u8,
        probe_author in 1u8..=5u8,
        probe_name in arb_tag_name(),
        probe_value in arb_tag_value(),
    ) {
        let mut claims: Vec<Claim> = Vec::with_capacity(raw_claims.len());
        let mut seen_ids: BTreeSet<[u8; 32]> = BTreeSet::new();

        for (idx, (subj_seed, auth_seed, name, value, is_local)) in raw_claims.into_iter().enumerate() {
            let subject = hash_from_u8(subj_seed);
            let author = author_from_u8(auth_seed);
            let claim = if is_local {
                let local_id = LocalClaim::id_for(&author, &subject, &name, value.as_deref());
                LocalClaim {
                    id: local_id,
                    author,
                    subject,
                    name,
                    value,
                }
                .as_claim()
            } else {
                let mut id_bytes = [0u8; 32];
                id_bytes[0] = u8::try_from(idx + 1).unwrap_or(1);
                id_bytes[31] = 0x55;
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author,
                    subject,
                    name,
                    value,
                    scope: TagScope::Shared,
                }
            };
            if seen_ids.insert(*claim.id.as_bytes()) {
                claims.push(claim);
            }
        }

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let q_subj = hash_from_u8(probe_subject);
        let q_auth = author_from_u8(probe_author);
        let q_val = probe_value.as_deref();

        // Alpha scans
        prop_assert_eq!(
            sorted_claim_ids(&index.subject(&q_subj)),
            filter_claim_ids(&claims, |c| c.subject == q_subj)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.subject_name(&q_subj, &probe_name)),
            filter_claim_ids(&claims, |c| c.subject == q_subj && c.name == probe_name)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.subject_name_value(&q_subj, &probe_name, q_val)),
            filter_claim_ids(&claims, |c| {
                c.subject == q_subj && c.name == probe_name && c.value.as_deref() == q_val
            })
        );

        // Omega scans
        prop_assert_eq!(
            sorted_claim_ids(&index.named(&probe_name)),
            filter_claim_ids(&claims, |c| c.name == probe_name)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.value(q_val)),
            filter_claim_ids(&claims, |c| c.value.as_deref() == q_val)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.value_name(q_val, &probe_name)),
            filter_claim_ids(&claims, |c| c.value.as_deref() == q_val && c.name == probe_name)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.value_name_subject(q_val, &probe_name, &q_subj)),
            filter_claim_ids(&claims, |c| {
                c.value.as_deref() == q_val && c.name == probe_name && c.subject == q_subj
            })
        );

        // Author scans
        prop_assert_eq!(
            sorted_claim_ids(&index.author(&q_auth)),
            filter_claim_ids(&claims, |c| c.author == q_auth)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.author_name(&q_auth, &probe_name)),
            filter_claim_ids(&claims, |c| c.author == q_auth && c.name == probe_name)
        );
        prop_assert_eq!(
            sorted_claim_ids(&index.author_name_value(&q_auth, &probe_name, q_val)),
            filter_claim_ids(&claims, |c| {
                c.author == q_auth && c.name == probe_name && c.value.as_deref() == q_val
            })
        );

        // Null-byte and bare-vs-empty isolation check on explicit sentinel claims.
        let sentinel_claims = [
            Claim {
                id: hash_from_u8(201),
                author: author_from_u8(1),
                subject: hash_from_u8(1),
                name: "a\0b".to_owned(),
                value: Some("a\0b".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: hash_from_u8(202),
                author: author_from_u8(1),
                subject: hash_from_u8(1),
                name: "k".to_owned(),
                value: Some(String::new()),
                scope: TagScope::Shared,
            },
            Claim {
                id: hash_from_u8(203),
                author: author_from_u8(1),
                subject: hash_from_u8(1),
                name: "k".to_owned(),
                value: None,
                scope: TagScope::Shared,
            },
        ];
        let sentinel_idx = TagIndex::new(&sentinel_claims);
        prop_assert!(sentinel_idx.named("a").is_empty(), "assertion failed");
        prop_assert!(sentinel_idx.value(Some("a")).is_empty(), "assertion failed");
        prop_assert_eq!(
            sorted_claim_ids(&sentinel_idx.subject_name_value(&hash_from_u8(1), "k", None)),
            vec![[203; 32]]
        );
        prop_assert_eq!(
            sorted_claim_ids(&sentinel_idx.subject_name_value(&hash_from_u8(1), "k", Some(""))),
            vec![[202; 32]]
        );
    }

    /// `search` and `search_terms` satisfy single-term equivalence, multi-term AND semantics,
    /// deterministic subject/claim ordering, permutation invariance over claims and terms, and
    /// at-most-once `subject_kind` memoization per subject.
    #[test]
    fn prop_search_terms_and_algebra_memoization_and_permutation_invariance(
        raw_claims in proptest::collection::vec(
            (
                1u8..=4u8,
                1u8..=3u8,
                arb_tag_name(),
                arb_tag_value(),
            ),
            0..=18,
        ),
        q_name in arb_tag_name(),
        q_val_mode in 0u8..3u8,
        q_val_str in arb_ascii_token(1, 8),
        q_author in 1u8..=3u8,
    ) {
        let claims: Vec<Claim> = raw_claims
            .into_iter()
            .enumerate()
            .map(|(idx, (subj_seed, auth_seed, name, value))| {
                let mut id_bytes = [0u8; 32];
                id_bytes[0] = u8::try_from(idx + 1).unwrap_or(1);
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author: author_from_u8(auth_seed),
                    subject: hash_from_u8(subj_seed),
                    name,
                    value,
                    scope: TagScope::Shared,
                }
            })
            .collect();

        let value_match = match q_val_mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact(&q_val_str),
        };

        // Single-term `search` equals 1-term `search_terms`.
        let single_hits = search(&claims, &q_name, value_match);
        let single_via_terms = search_terms(
            &claims,
            &[Term::Name {
                name: &q_name,
                value: value_match,
            }],
            |_| None,
        );
        prop_assert_eq!(&single_hits, &single_via_terms);

        // Subject kinds: 1 & 2 are DOCUMENT_KIND, 3 is REMOVAL_KIND, 4 is unknown (None).
        let kind_of = |subject: &Hash| -> Option<String> {
            match subject.as_bytes()[0] {
                1 | 2 => Some(DOCUMENT_KIND.to_owned()),
                3 => Some(REMOVAL_KIND.to_owned()),
                _ => None,
            }
        };

        // Multi-term AND with duplicate SubjectKind terms verifies memoization (<= 1 call/subject).
        let calls: RefCell<HashMap<Hash, usize>> = RefCell::new(HashMap::new());
        let terms = [
            Term::Name {
                name: &q_name,
                value: value_match,
            },
            Term::Author(author_from_u8(q_author)),
            Term::SubjectKind(DOCUMENT_KIND),
            Term::SubjectKind(DOCUMENT_KIND),
        ];
        let hits: Vec<Hit> = search_terms(&claims, &terms, |s| {
            *calls.borrow_mut().entry(*s).or_insert(0) += 1;
            kind_of(s)
        });
        for count in calls.borrow().values() {
            prop_assert!(*count <= 1, "assertion failed");
        }

        // Strict ordering by subject ID bytes, and each hit's claims sorted by claim ID bytes.
        for pair in hits.windows(2) {
            prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes(), "assertion failed");
        }
        for hit in &hits {
            prop_assert_eq!(kind_of(&hit.subject).as_deref(), Some(DOCUMENT_KIND));
            for pair in hit.claims.windows(2) {
                prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes(), "assertion failed");
            }
        }

        // Permutation invariance over both `claims` and `terms`.
        let mut rev_claims = claims.clone();
        rev_claims.reverse();
        let mut rev_terms = terms;
        rev_terms.reverse();
        let rev_hits = search_terms(&rev_claims, &rev_terms, kind_of);
        prop_assert_eq!(&hits, &rev_hits);

        // Kind-only search returns every live claim on each DOCUMENT_KIND subject.
        let doc_only_hits = search_terms(&claims, &[Term::SubjectKind(DOCUMENT_KIND)], kind_of);
        for hit in &doc_only_hits {
            let expected_ids = filter_claim_ids(&claims, |c| c.subject == hit.subject);
            let actual_ids: Vec<[u8; 32]> = hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
            prop_assert_eq!(actual_ids, expected_ids);
        }

        // Empty term set returns every subject present in `claims` with all of its live claims.
        let all_hits = search_terms(&claims, &[], kind_of);
        let distinct_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();
        prop_assert_eq!(all_hits.len(), distinct_subjects.len());
    }

    /// `LocalClaim::id_for` is deterministic, sensitive to author/subject, length-prefixed against
    /// concatenation collisions, and `TagScope::parse` round-trips case-insensitively while
    /// rejecting unknown scopes.
    #[test]
    fn prop_local_claim_id_domain_separation_and_scope_roundtrip(
        author_a in any::<u8>(),
        subject_a in any::<u8>(),
        prefix in arb_ascii_token(1, 8),
        middle in arb_ascii_token(1, 8),
        suffix in arb_ascii_token(1, 8),
        bad_scope in arb_ascii_token(1, 12),
    ) {
        let auth = author_from_u8(author_a);
        let subj = hash_from_u8(subject_a);

        // Determinism
        let id1 = LocalClaim::id_for(&auth, &subj, &prefix, Some(&suffix));
        let id2 = LocalClaim::id_for(&auth, &subj, &prefix, Some(&suffix));
        prop_assert_eq!(id1, id2);

        // Length-prefix separation: (prefix, middle + suffix) != (prefix + middle, suffix)
        let left_val = format!("{middle}{suffix}");
        let right_name = format!("{prefix}{middle}");
        let id_left = LocalClaim::id_for(&auth, &subj, &prefix, Some(&left_val));
        let id_right = LocalClaim::id_for(&auth, &subj, &right_name, Some(&suffix));
        prop_assert_ne!(id_left, id_right);

        // Bare (None) vs empty string (Some("")) separation
        let id_bare = LocalClaim::id_for(&auth, &subj, &prefix, None);
        let id_empty = LocalClaim::id_for(&auth, &subj, &prefix, Some(""));
        prop_assert_ne!(id_bare, id_empty);

        // Author and subject sensitivity
        let other_auth = author_from_u8(author_a.wrapping_add(1));
        let other_subj = hash_from_u8(subject_a.wrapping_add(1));
        prop_assert_ne!(id1, LocalClaim::id_for(&other_auth, &subj, &prefix, Some(&suffix)));
        prop_assert_ne!(id1, LocalClaim::id_for(&auth, &other_subj, &prefix, Some(&suffix)));

        // LocalClaim::as_claim sets TagScope::Local
        let local = LocalClaim {
            id: id1,
            author: auth,
            subject: subj,
            name: prefix,
            value: Some(suffix),
        };
        let as_claim = local.as_claim();
        prop_assert_eq!(as_claim.scope, TagScope::Local);
        prop_assert_eq!(as_claim.id, id1);

        // TagScope::parse round-trips case-insensitively and rejects arbitrary invalid names
        prop_assert_eq!(TagScope::parse(TagScope::Shared.as_str()), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("SHARED"), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse(TagScope::Local.as_str()), Ok(TagScope::Local));
        prop_assert_eq!(TagScope::parse("LoCaL"), Ok(TagScope::Local));
        if !matches!(bad_scope.to_ascii_lowercase().as_str(), "shared" | "local") {
            prop_assert!(matches!(TagScope::parse(&bad_scope), Err(TagError::Field(_))), "assertion failed");
        }
    }
}
