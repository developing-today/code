//! Offline-replay verification tests for `id_store::name_candidates` (A-9121.1).
//!
//! These deterministic, synchronous tests verify canonical encoding stability,
//! domain-separated signing identity, path and label validation boundaries,
//! NFKC full case-folding spelling preservation, cross-profile isolation,
//! collision-preserving insertion-order invariance, and signer authorization
//! filtering during offline replay.

use std::collections::BTreeSet;
use std::iter;

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NAME_CANDIDATE_DOMAIN, NameCandidate, NameCandidateError,
    NameCandidateStore, NamePath, RECORD_VERSION,
};

fn deterministic_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

#[test]
fn offline_replay_domain_version_and_canonical_bytes_stability() -> Result<(), NameCandidateError> {
    assert_eq!(NAME_CANDIDATE_DOMAIN, "id.name-candidate/v1");
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(MAX_LABEL_BYTES, 256);

    let key = deterministic_key(0x11);
    let path = NamePath::new(["org", "Docs", "README.md"], ComparisonProfile::Exact)?;
    let target = b"target-digest-v1".to_vec();

    let first = NameCandidate::sign(
        path.clone(),
        target.clone(),
        "local-registry",
        "workspace/main",
        42,
        &key,
    )?;
    let second = NameCandidate::sign(path, target, "local-registry", "workspace/main", 42, &key)?;

    first.verify()?;
    second.verify()?;

    let first_bytes = first.canonical_bytes()?;
    let second_bytes = second.canonical_bytes()?;
    assert_eq!(first_bytes, second_bytes);

    let first_id = first.candidate_id()?;
    let expected_id = ContentId::of_bytes(HashProfile::RawBlake3_256, &first_bytes)?;
    assert_eq!(first_id, expected_id);
    assert_eq!(first_id, second.candidate_id()?);

    assert_eq!(first.name().components(), &["org", "Docs", "README.md"]);
    assert_eq!(first.name().profile(), ComparisonProfile::Exact);
    assert_eq!(first.target(), b"target-digest-v1");
    assert_eq!(first.source(), "local-registry");
    assert_eq!(first.scope(), "workspace/main");
    assert_eq!(first.signer(), &key.verifying_key().to_bytes());
    Ok(())
}

#[test]
fn offline_replay_name_path_rejects_empty_and_control_characters() -> Result<(), NameCandidateError>
{
    for profile in [ComparisonProfile::Exact, ComparisonProfile::NfkcCaseFold] {
        assert!(matches!(
            NamePath::new(iter::empty::<&str>(), profile),
            Err(NameCandidateError::Invalid(_))
        ));
        assert!(matches!(
            NamePath::new(["docs", ""], profile),
            Err(NameCandidateError::Invalid(_))
        ));
        for bad_component in [
            "null\0byte",
            "line\nbreak",
            "carriage\rreturn",
            "tab\tchar",
            "del\u{007f}char",
            "nel\u{0085}char",
        ] {
            assert!(
                matches!(
                    NamePath::new(["valid", bad_component], profile),
                    Err(NameCandidateError::Invalid(_))
                ),
                "expected control character rejection for {bad_component:?}"
            );
        }
    }

    let preserved = NamePath::new(["Übersicht", "Straße"], ComparisonProfile::NfkcCaseFold)?;
    assert_eq!(preserved.components(), &["Übersicht", "Straße"]);
    Ok(())
}

#[test]
fn offline_replay_label_validation_enforces_bounds_and_visibility() -> Result<(), NameCandidateError>
{
    let key = deterministic_key(0x22);
    let path = NamePath::new(["notes", "plan"], ComparisonProfile::Exact)?;

    assert!(matches!(
        NameCandidate::sign(path.clone(), b"t".to_vec(), "", "scope", 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
    assert!(matches!(
        NameCandidate::sign(path.clone(), b"t".to_vec(), "source", "", 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
    assert!(matches!(
        NameCandidate::sign(path.clone(), b"t".to_vec(), "src\0evil", "scope", 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
    assert!(matches!(
        NameCandidate::sign(
            path.clone(),
            b"t".to_vec(),
            "source",
            "scope\ninjected",
            1,
            &key
        ),
        Err(NameCandidateError::Invalid(_))
    ));

    let max_label = "a".repeat(MAX_LABEL_BYTES);
    let over_label = "a".repeat(MAX_LABEL_BYTES + 1);

    let boundary = NameCandidate::sign(
        path.clone(),
        b"t".to_vec(),
        max_label.clone(),
        max_label,
        1,
        &key,
    )?;
    boundary.verify()?;

    assert!(matches!(
        NameCandidate::sign(
            path.clone(),
            b"t".to_vec(),
            over_label.clone(),
            "scope",
            1,
            &key
        ),
        Err(NameCandidateError::Invalid(_))
    ));
    assert!(matches!(
        NameCandidate::sign(path, b"t".to_vec(), "source", over_label, 1, &key),
        Err(NameCandidateError::Invalid(_))
    ));
    Ok(())
}

#[test]
fn offline_replay_nfkc_case_fold_preserves_original_spelling_and_unifies_lookup()
-> Result<(), NameCandidateError> {
    let key = deterministic_key(0x33);
    let mut store = NameCandidateStore::default();

    let variants = [
        (["Straße", "ﬁle"], b"target-a".to_vec()),
        (["STRASSE", "FILE"], b"target-b".to_vec()),
        (["STRAẞE", "file"], b"target-c".to_vec()),
    ];

    for (components, target) in variants {
        let path = NamePath::new(components, ComparisonProfile::NfkcCaseFold)?;
        let candidate = NameCandidate::sign(path, target, "import", "shared", 10, &key)?;
        store.insert(candidate)?;
    }

    let mut authorized = BTreeSet::new();
    authorized.insert(key.verifying_key().to_bytes());

    let lookup = NamePath::new(["strasse", "file"], ComparisonProfile::NfkcCaseFold)?;
    let matches = store.query(&lookup, &authorized)?;
    assert_eq!(matches.len(), 3);

    let preserved_spellings: BTreeSet<Vec<String>> = matches
        .iter()
        .map(|candidate| candidate.name().components().to_vec())
        .collect();
    assert!(preserved_spellings.contains(&vec!["Straße".to_owned(), "ﬁle".to_owned()]));
    assert!(preserved_spellings.contains(&vec!["STRASSE".to_owned(), "FILE".to_owned()]));
    assert!(preserved_spellings.contains(&vec!["STRAẞE".to_owned(), "file".to_owned()]));

    for candidate in &matches {
        assert_eq!(
            candidate.name().comparison_key(),
            vec!["strasse".to_owned(), "file".to_owned()]
        );
    }
    Ok(())
}

#[test]
fn offline_replay_exact_profile_and_cross_profile_isolation() -> Result<(), NameCandidateError> {
    let key = deterministic_key(0x44);
    let mut store = NameCandidateStore::default();

    let exact_upper = NameCandidate::sign(
        NamePath::new(["Docs", "Straße"], ComparisonProfile::Exact)?,
        b"exact-upper".to_vec(),
        "src",
        "scope",
        1,
        &key,
    )?;
    let exact_lower = NameCandidate::sign(
        NamePath::new(["docs", "strasse"], ComparisonProfile::Exact)?,
        b"exact-lower".to_vec(),
        "src",
        "scope",
        1,
        &key,
    )?;
    let folded = NameCandidate::sign(
        NamePath::new(["Docs", "Straße"], ComparisonProfile::NfkcCaseFold)?,
        b"folded".to_vec(),
        "src",
        "scope",
        1,
        &key,
    )?;

    store.insert(exact_upper)?;
    store.insert(exact_lower)?;
    store.insert(folded)?;

    let mut authorized = BTreeSet::new();
    authorized.insert(key.verifying_key().to_bytes());

    let exact_hits = store.query(
        &NamePath::new(["Docs", "Straße"], ComparisonProfile::Exact)?,
        &authorized,
    )?;
    assert_eq!(exact_hits.len(), 1);
    assert_eq!(exact_hits[0].target(), b"exact-upper");

    let folded_hits = store.query(
        &NamePath::new(["DOCS", "STRASSE"], ComparisonProfile::NfkcCaseFold)?,
        &authorized,
    )?;
    assert_eq!(folded_hits.len(), 1);
    assert_eq!(folded_hits[0].target(), b"folded");
    Ok(())
}

#[test]
fn offline_replay_collision_preservation_and_insertion_order_invariance()
-> Result<(), NameCandidateError> {
    let key_a = deterministic_key(0x51);
    let key_b = deterministic_key(0x52);

    let c1 = NameCandidate::sign(
        NamePath::new(["ΣΣς"], ComparisonProfile::NfkcCaseFold)?,
        b"target-1".to_vec(),
        "peer-a",
        "team",
        100,
        &key_a,
    )?;
    let c2 = NameCandidate::sign(
        NamePath::new(["σσσ"], ComparisonProfile::NfkcCaseFold)?,
        b"target-2".to_vec(),
        "peer-b",
        "team",
        101,
        &key_b,
    )?;
    let c3 = NameCandidate::sign(
        NamePath::new(["ΣΣς"], ComparisonProfile::NfkcCaseFold)?,
        b"target-1".to_vec(),
        "peer-a",
        "team",
        102,
        &key_a,
    )?;
    let c1_duplicate = c1.clone();

    let mut forward = NameCandidateStore::default();
    for candidate in [c1.clone(), c2.clone(), c3.clone(), c1_duplicate.clone()] {
        forward.insert(candidate)?;
    }

    let mut reverse = NameCandidateStore::default();
    for candidate in [c1_duplicate, c3, c2, c1] {
        reverse.insert(candidate)?;
    }

    let mut authorized = BTreeSet::new();
    authorized.insert(key_a.verifying_key().to_bytes());
    authorized.insert(key_b.verifying_key().to_bytes());

    let query = NamePath::new(["ΣΣΣ"], ComparisonProfile::NfkcCaseFold)?;
    let forward_results = forward.query(&query, &authorized)?;
    let reverse_results = reverse.query(&query, &authorized)?;

    assert_eq!(forward_results.len(), 4);
    assert_eq!(forward_results, reverse_results);

    for pair in forward_results.windows(2) {
        let left_digest = pair[0].candidate_id()?.digest().to_vec();
        let right_digest = pair[1].candidate_id()?.digest().to_vec();
        assert!(left_digest <= right_digest);
    }
    Ok(())
}

#[test]
fn offline_replay_authorization_filtering_excludes_untrusted_signers()
-> Result<(), NameCandidateError> {
    let key_a = deterministic_key(0x61);
    let key_b = deterministic_key(0x62);
    let key_c = deterministic_key(0x63);
    let unseen_key = deterministic_key(0x64);

    let path = NamePath::new(["service", "endpoint"], ComparisonProfile::Exact)?;
    let mut store = NameCandidateStore::default();
    store.insert(NameCandidate::sign(
        path.clone(),
        b"endpoint-a".to_vec(),
        "peer-a",
        "prod",
        1,
        &key_a,
    )?)?;
    store.insert(NameCandidate::sign(
        path.clone(),
        b"endpoint-b".to_vec(),
        "peer-b",
        "prod",
        1,
        &key_b,
    )?)?;
    store.insert(NameCandidate::sign(
        path.clone(),
        b"endpoint-c".to_vec(),
        "peer-c",
        "prod",
        1,
        &key_c,
    )?)?;

    let mut only_a = BTreeSet::new();
    only_a.insert(key_a.verifying_key().to_bytes());
    let hits_a = store.query(&path, &only_a)?;
    assert_eq!(hits_a.len(), 1);
    assert_eq!(hits_a[0].target(), b"endpoint-a");

    let mut b_and_c = BTreeSet::new();
    b_and_c.insert(key_b.verifying_key().to_bytes());
    b_and_c.insert(key_c.verifying_key().to_bytes());
    let hits_bc = store.query(&path, &b_and_c)?;
    assert_eq!(hits_bc.len(), 2);
    assert!(
        hits_bc
            .iter()
            .all(|c| c.signer() != &key_a.verifying_key().to_bytes())
    );

    let mut only_unseen = BTreeSet::new();
    only_unseen.insert(unseen_key.verifying_key().to_bytes());
    assert!(store.query(&path, &only_unseen)?.is_empty());

    let empty = BTreeSet::new();
    assert!(store.query(&path, &empty)?.is_empty());
    Ok(())
}

#[test]
fn offline_replay_freshness_source_scope_and_target_bind_candidate_identity()
-> Result<(), NameCandidateError> {
    let key_a = deterministic_key(0x71);
    let key_b = deterministic_key(0x72);
    let exact_path = NamePath::new(["vault", "secret"], ComparisonProfile::Exact)?;
    let folded_path = NamePath::new(["vault", "secret"], ComparisonProfile::NfkcCaseFold)?;

    let baseline = NameCandidate::sign(
        exact_path.clone(),
        b"target-1".to_vec(),
        "source-1",
        "scope-1",
        10,
        &key_a,
    )?;
    let diff_target = NameCandidate::sign(
        exact_path.clone(),
        b"target-2".to_vec(),
        "source-1",
        "scope-1",
        10,
        &key_a,
    )?;
    let diff_source = NameCandidate::sign(
        exact_path.clone(),
        b"target-1".to_vec(),
        "source-2",
        "scope-1",
        10,
        &key_a,
    )?;
    let diff_scope = NameCandidate::sign(
        exact_path.clone(),
        b"target-1".to_vec(),
        "source-1",
        "scope-2",
        10,
        &key_a,
    )?;
    let diff_freshness = NameCandidate::sign(
        exact_path.clone(),
        b"target-1".to_vec(),
        "source-1",
        "scope-1",
        11,
        &key_a,
    )?;
    let diff_signer = NameCandidate::sign(
        exact_path,
        b"target-1".to_vec(),
        "source-1",
        "scope-1",
        10,
        &key_b,
    )?;
    let diff_profile = NameCandidate::sign(
        folded_path,
        b"target-1".to_vec(),
        "source-1",
        "scope-1",
        10,
        &key_a,
    )?;

    let mut ids = BTreeSet::new();
    let mut encodings = BTreeSet::new();
    for candidate in [
        baseline,
        diff_target,
        diff_source,
        diff_scope,
        diff_freshness,
        diff_signer,
        diff_profile,
    ] {
        candidate.verify()?;
        let bytes = candidate.canonical_bytes()?;
        let digest = candidate.candidate_id()?.digest().to_vec();
        assert!(encodings.insert(bytes));
        assert!(ids.insert(digest));
    }
    assert_eq!(ids.len(), 7);

    assert!(!format!("{}", NameCandidateError::BadKey).is_empty());
    assert!(!format!("{}", NameCandidateError::BadSignature).is_empty());
    assert!(!format!("{}", NameCandidateError::Invalid("bad field")).is_empty());
    Ok(())
}
