//! Reference oracle for A9121-name-candidates.
//!
//! The candidate multiset is the oracle: signatures must verify, authorized
//! signers are the only visible claims, original spelling survives lookup,
//! and comparison-profile collisions return every matching candidate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/name_candidates.rs"]
mod name_candidates;

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use name_candidates::{ComparisonProfile, NameCandidate, NameCandidateStore, NamePath};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn nfkc_casefold_lookup_preserves_colliding_original_names() {
    let alice = key(1);
    let bob = key(2);
    let profile = ComparisonProfile::NfkcCaseFold;
    let mut store = NameCandidateStore::default();

    let first = NameCandidate::sign(
        NamePath::new(["Docs", "Readme"], profile).unwrap(),
        b"target-a".to_vec(),
        "import-a",
        "tenant-a",
        10,
        &alice,
    )
    .unwrap();
    let second = NameCandidate::sign(
        NamePath::new(["docs", "README"], profile).unwrap(),
        b"target-b".to_vec(),
        "import-b",
        "tenant-a",
        11,
        &alice,
    )
    .unwrap();
    let unauthorized = NameCandidate::sign(
        NamePath::new(["DOCS", "readme"], profile).unwrap(),
        b"private-target".to_vec(),
        "private",
        "tenant-a",
        12,
        &bob,
    )
    .unwrap();

    store.insert(first).unwrap();
    store.insert(second).unwrap();
    store.insert(unauthorized).unwrap();

    let mut authorized = BTreeSet::new();
    authorized.insert(alice.verifying_key().to_bytes());
    let results = store
        .query(
            &NamePath::new(["dÓcs", "readme"], profile).unwrap(),
            &authorized,
        )
        .unwrap();

    assert_eq!(results.len(), 0, "accented input is not the same key");

    let results = store
        .query(
            &NamePath::new(["DOCS", "README"], profile).unwrap(),
            &authorized,
        )
        .unwrap();
    assert_eq!(results.len(), 2, "collision candidates are not collapsed");
    assert_eq!(
        results
            .iter()
            .map(|candidate| candidate.target())
            .collect::<Vec<_>>(),
        vec![b"target-a".as_slice(), b"target-b".as_slice()]
    );
    assert_eq!(results[0].name().components(), &["Docs", "Readme"]);
    assert_eq!(results[1].name().components(), &["docs", "README"]);
    assert_eq!(results[0].source(), "import-a");
    assert_eq!(results[0].scope(), "tenant-a");
}

#[test]
fn exact_profile_does_not_fold_names() {
    let signer = key(3);
    let exact = ComparisonProfile::Exact;
    let mut store = NameCandidateStore::default();
    let candidate = NameCandidate::sign(
        NamePath::new(["Docs"], exact).unwrap(),
        b"target".to_vec(),
        "source",
        "tenant-a",
        1,
        &signer,
    )
    .unwrap();
    store.insert(candidate).unwrap();

    let mut authorized = BTreeSet::new();
    authorized.insert(signer.verifying_key().to_bytes());
    assert_eq!(
        store
            .query(&NamePath::new(["docs"], exact).unwrap(), &authorized)
            .unwrap(),
        [] as [NameCandidate; 0]
    );
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(24))]

    #[test]
    fn incremental_name_folding_matches_an_independent_spelling_model(
        edits in proptest::collection::vec((0usize..6, proptest::bool::ANY), 1..9),
    ) {
        // Independent fixture classes: case and width fold; accents do not.
        let names = ["Docs", "DOCS", "Ｄｏｃｓ", "notes", "NÓTES", "nótes"];
        let classes = [0, 0, 0, 1, 2, 2];
        let signer = key(4);
        let authorized = BTreeSet::from([signer.verifying_key().to_bytes()]);
        let mut store = NameCandidateStore::default();
        let mut model = Vec::new();
        let profile = |folded| if folded { ComparisonProfile::NfkcCaseFold } else { ComparisonProfile::Exact };
        for (i, (spelling, folded)) in edits.into_iter().enumerate() {
            let target = u8::try_from(i).unwrap();
            let candidate = NameCandidate::sign(
                NamePath::new([names[spelling]], profile(folded)).unwrap(),
                vec![target], "fixture", "test-scope", u64::from(target), &signer,
            ).unwrap();
            store.insert(candidate).unwrap();
            model.push((spelling, folded, target));

            for query in 0..names.len() {
                for query_folded in [false, true] {
                    let name = NamePath::new([names[query]], profile(query_folded)).unwrap();
                    let results = store.query(&name, &authorized).unwrap();
                    let mut actual: Vec<_> = results.iter()
                        .map(|item| (item.target()[0], item.name().components()[0].as_str()))
                        .collect();
                    actual.sort_unstable();
                    let expected: Vec<_> = model.iter()
                        .filter(|&&(source, regime, _)| {
                            regime == query_folded && if query_folded {
                                classes[source] == classes[query]
                            } else {
                                source == query
                            }
                        })
                        .map(|&(source, _, id)| (id, names[source]))
                        .collect();
                    proptest::prop_assert_eq!(actual, expected, "query {}, folded {}", query, query_folded);
                }
            }
        }
    }
}
