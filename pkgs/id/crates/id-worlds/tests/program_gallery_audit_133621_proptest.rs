//! Property-based and boundary audit tests for [`id_worlds::program_gallery`].
//!
//! Covers:
//! - CRDT join laws (commutativity, idempotence, monotonicity) for
//!   [`Gallery::sync_tombstones`] across mixed author and operator tombstones;
//! - Reviewed-posture admission lifecycle (`pending`, `approve`, `refuse`,
//!   `reinstate`, and posture-switch persistence of refusals);
//! - Isolation between signed bundle metadata and mutable operator overlays /
//!   revision-monotonic [`SignedCollection`] featuring;
//! - Permutation-invariant [`SearchIndex::rebuild`] ranking and `MAX_SEARCH_RESULTS`
//!   capping;
//! - Fail-closed operator tombstone key revocation guards and boundary errors.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_gallery_admission::{
    AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, ProgramTombstone,
    ReasonClass, SignedProgramTombstone, TombstoneRole, TombstoneSet,
};
use id_worlds::program_gallery_operator::{OperatorError, OperatorOverlay, SignedCollection};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry, RegistryError};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_hex(key: &SigningKey) -> String {
    encode_hex(&key.verifying_key().to_bytes())
}

fn make_bundle(
    author: &SigningKey,
    name: &str,
    version: u64,
    description: &str,
    categories: &[&str],
) -> Result<ProgramBundle, String> {
    export(
        format!("{name}-payload-v{version}").into_bytes(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: Some(description),
            categories,
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .map_err(|err| format!("failed to export test bundle {name} v{version}: {err}"))
}

fn make_tombstone(
    signer: &SigningKey,
    role: TombstoneRole,
    record: ProgramIdentity,
    seq: u64,
    reason: ReasonClass,
) -> Result<SignedProgramTombstone, String> {
    let issuer = key_hex(signer);
    SignedProgramTombstone::sign(
        &ProgramTombstone {
            record,
            role,
            issuer,
            seq,
            issued_at: 1_800_000_000_u64.saturating_add(seq),
            reason,
            note: None,
        },
        signer,
    )
    .map_err(|err| format!("failed to sign tombstone: {err}"))
}

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
        Just(ReasonClass::IllegalContent),
    ]
}

fn portable_token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_tombstone_sync_is_commutative_idempotent_and_monotonic(
        r1 in reason_strategy(),
        r2 in reason_strategy(),
        r3 in reason_strategy(),
        seq_a in 1u64..100,
        seq_b in 1u64..100,
        seq_op in 1u64..100,
    ) {
        let alice = signing_key(11);
        let bob = signing_key(12);
        let operator = signing_key(19);
        let op_hex = key_hex(&operator);

        let Ok(b1) = make_bundle(&alice, "alpha", 1, "Alpha game.", &["arcade"]) else {
            return Err(TestCaseError::fail("export b1 failed"));
        };
        let Ok(b2) = make_bundle(&bob, "beta", 2, "Beta board.", &["board"]) else {
            return Err(TestCaseError::fail("export b2 failed"));
        };
        let Ok(b3) = make_bundle(&alice, "gamma", 3, "Gamma puzzle.", &["puzzle"]) else {
            return Err(TestCaseError::fail("export b3 failed"));
        };

        let mut trusted = BTreeSet::new();
        trusted.insert(op_hex);
        let cfg = AdmissionConfig {
            trusted_tombstone_keys: trusted.clone(),
            ..AdmissionConfig::default()
        };

        let mut g_ab = Gallery::new(Registry::in_memory(AdmitAll));
        let mut g_ba = Gallery::new(Registry::in_memory(AdmitAll));
        if g_ab.set_admission_config(cfg.clone()).is_err()
            || g_ba.set_admission_config(cfg).is_err()
        {
            return Err(TestCaseError::fail("set_admission_config failed"));
        }

        for bundle in [&b1, &b2, &b3] {
            let bytes = bundle.to_bytes();
            if g_ab.publish(&bytes).is_err() || g_ba.publish(&bytes).is_err() {
                return Err(TestCaseError::fail("initial publish failed"));
            }
        }

        let Ok(t_author_a) = make_tombstone(&alice, TombstoneRole::Author, b1.identity(), seq_a, r1)
        else {
            return Err(TestCaseError::fail("sign t_author_a failed"));
        };
        let Ok(t_author_b) = make_tombstone(&bob, TombstoneRole::Author, b2.identity(), seq_b, r2)
        else {
            return Err(TestCaseError::fail("sign t_author_b failed"));
        };
        let Ok(t_operator) = make_tombstone(&operator, TombstoneRole::Operator, b2.identity(), seq_op, r3)
        else {
            return Err(TestCaseError::fail("sign t_operator failed"));
        };

        let mut set_a = TombstoneSet::default();
        let mut set_b = TombstoneSet::default();
        if set_a.apply(t_author_a, &trusted).is_err()
            || set_a.apply(t_author_b, &trusted).is_err()
            || set_b.apply(t_operator, &trusted).is_err()
        {
            return Err(TestCaseError::fail("remote TombstoneSet::apply failed"));
        }

        let Ok(changed_ab_1) = g_ab.sync_tombstones(&set_a) else {
            return Err(TestCaseError::fail("g_ab sync set_a failed"));
        };
        let Ok(changed_ab_2) = g_ab.sync_tombstones(&set_b) else {
            return Err(TestCaseError::fail("g_ab sync set_b failed"));
        };
        let Ok(changed_ba_1) = g_ba.sync_tombstones(&set_b) else {
            return Err(TestCaseError::fail("g_ba sync set_b failed"));
        };
        let Ok(changed_ba_2) = g_ba.sync_tombstones(&set_a) else {
            return Err(TestCaseError::fail("g_ba sync set_a failed"));
        };

        prop_assert!(changed_ab_1 >= 1);
        prop_assert!(changed_ab_2 >= 1);
        prop_assert!(changed_ba_1 >= 1);
        prop_assert!(changed_ba_2 >= 1);

        // Commutativity: identical converged tombstone sets, listings, and search results.
        prop_assert_eq!(g_ab.tombstones(), g_ba.tombstones());
        prop_assert_eq!(
            g_ab.list(&ListQuery::default()),
            g_ba.list(&ListQuery::default())
        );
        let Ok(search_ab) = g_ab.search(&SearchQuery::default()) else {
            return Err(TestCaseError::fail("g_ab search failed"));
        };
        let Ok(search_ba) = g_ba.search(&SearchQuery::default()) else {
            return Err(TestCaseError::fail("g_ba search failed"));
        };
        prop_assert_eq!(&search_ab, &search_ba);
        prop_assert_eq!(search_ab.len(), 1);

        // Idempotence: re-syncing either set produces 0 changes.
        let Ok(replay_a) = g_ab.sync_tombstones(&set_a) else {
            return Err(TestCaseError::fail("replay set_a failed"));
        };
        let Ok(replay_b) = g_ab.sync_tombstones(&set_b) else {
            return Err(TestCaseError::fail("replay set_b failed"));
        };
        prop_assert_eq!(replay_a, 0);
        prop_assert_eq!(replay_b, 0);

        // Monotonicity: tombstoned bundles are unlisted, unfetchable, and rejected on republish.
        let h1 = &b1.manifest().content_hash;
        let h2 = &b2.manifest().content_hash;
        let h3 = &b3.manifest().content_hash;
        prop_assert!(!g_ab.lists(h1));
        prop_assert!(!g_ab.lists(h2));
        prop_assert!(g_ab.lists(h3));
        prop_assert!(g_ab.fetch(h1).is_none());
        prop_assert!(g_ab.fetch(h2).is_none());
        prop_assert!(g_ab.fetch(h3).is_some());
        prop_assert!(matches!(
            g_ab.publish(&b1.to_bytes()),
            Err(RegistryError::Tombstoned(_))
        ));
    }

    #[test]
    fn prop_reviewed_posture_refuse_and_reinstate_preserve_visibility_invariants(
        reason in reason_strategy(),
        at in 1u64..1_000_000,
        delta in 0u64..10_000,
    ) {
        let alice = signing_key(21);
        let Ok(approved_bundle) = make_bundle(&alice, "approved-app", 1, "Good app.", &["arcade"])
        else {
            return Err(TestCaseError::fail("export approved_bundle failed"));
        };
        let Ok(refused_bundle) = make_bundle(&alice, "refused-app", 1, "Review app.", &["puzzle"])
        else {
            return Err(TestCaseError::fail("export refused_bundle failed"));
        };
        let h_ok = approved_bundle.manifest().content_hash.clone();
        let h_ref = refused_bundle.manifest().content_hash.clone();

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        if gallery
            .set_admission_config(AdmissionConfig {
                posture: AdmissionPosture::Reviewed,
                ..AdmissionConfig::default()
            })
            .is_err()
        {
            return Err(TestCaseError::fail("set reviewed posture failed"));
        }

        if gallery.publish(&approved_bundle.to_bytes()).is_err()
            || gallery.publish(&refused_bundle.to_bytes()).is_err()
        {
            return Err(TestCaseError::fail("publish under reviewed posture failed"));
        }

        prop_assert_eq!(gallery.pending().len(), 2);
        prop_assert!(!gallery.lists(&h_ok));
        prop_assert!(!gallery.lists(&h_ref));
        prop_assert!(gallery.fetch(&h_ok).is_none());
        prop_assert!(gallery.fetch(&h_ref).is_none());

        if gallery.approve(&h_ok).is_err() {
            return Err(TestCaseError::fail("approve failed"));
        }
        let Ok(refused_entry) = gallery.refuse(&h_ref, reason, at, None) else {
            return Err(TestCaseError::fail("refuse failed"));
        };
        prop_assert_eq!(refused_entry.action, AdmissionAction::Refused);
        prop_assert!(gallery.pending().is_empty());
        prop_assert!(gallery.lists(&h_ok));
        prop_assert!(!gallery.lists(&h_ref));
        prop_assert_eq!(gallery.unlisted_by(&h_ref), Some(&refused_entry));

        // Switching to Open posture does NOT unhide a refused record.
        if gallery.set_admission_config(AdmissionConfig::default()).is_err() {
            return Err(TestCaseError::fail("switch to Open posture failed"));
        }
        prop_assert!(!gallery.lists(&h_ref));
        prop_assert!(gallery.fetch(&h_ref).is_none());

        // Reinstating reverses the refusal and restores visibility and searchability.
        let Ok(reinstated) = gallery.reinstate(&h_ref, at.saturating_add(delta), None) else {
            return Err(TestCaseError::fail("reinstate failed"));
        };
        prop_assert_eq!(reinstated.action, AdmissionAction::Reinstated);
        prop_assert_eq!(reinstated.reverses, Some(refused_entry.sequence));
        prop_assert!(gallery.unlisted_by(&h_ref).is_none());
        prop_assert!(gallery.lists(&h_ref));
        prop_assert!(gallery.fetch(&h_ref).is_some());
        let Ok(hits) = gallery.search(&SearchQuery::default()) else {
            return Err(TestCaseError::fail("search after reinstate failed"));
        };
        prop_assert_eq!(hits.len(), 2);
    }

    #[test]
    fn prop_operator_overlay_and_collections_stay_isolated_and_revision_monotonic(
        tag in portable_token_strategy(),
        col_name in portable_token_strategy(),
        rev_low in 1u64..1_000,
        rev_bump in 1u64..1_000,
    ) {
        let author = signing_key(31);
        let operator = signing_key(32);
        let author_hex = key_hex(&author);
        let op_hex = key_hex(&operator);

        let Ok(bundle) = make_bundle(&author, "marble", 1, "Rolling marbles.", &["board"]) else {
            return Err(TestCaseError::fail("export bundle failed"));
        };
        let hash = bundle.manifest().content_hash.clone();

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        if gallery.publish(&bundle.to_bytes()).is_err() {
            return Err(TestCaseError::fail("publish failed"));
        }

        let mut overlay = OperatorOverlay::default();
        overlay.authors.insert(author_hex.clone(), vec![tag.clone()]);
        overlay.programs.insert(hash, vec![tag.clone()]);
        if gallery.set_overlay(overlay).is_err() {
            return Err(TestCaseError::fail("set_overlay failed"));
        }

        let Ok(page) = gallery.author_page(&author_hex) else {
            return Err(TestCaseError::fail("author_page failed"));
        };
        prop_assert_eq!(page.author, author_hex);
        prop_assert_eq!(page.operator_tags, vec![tag]);
        prop_assert_eq!(page.records.len(), 1);
        for rec in &page.records {
            let Ok(manifest) = rec.verify() else {
                return Err(TestCaseError::fail("record verify failed"));
            };
            prop_assert_eq!(manifest.categories, vec!["board".to_owned()]);
        }

        // Collection featuring is monotonic in revision.
        let rev_high = rev_low.saturating_add(rev_bump);
        let Ok(c_low) = SignedCollection::sign(
            &col_name,
            "Low Rev",
            rev_low,
            vec![bundle.identity()],
            &operator,
        ) else {
            return Err(TestCaseError::fail("sign c_low failed"));
        };
        let Ok(c_high) = SignedCollection::sign(
            &col_name,
            "High Rev",
            rev_high,
            vec![bundle.identity()],
            &operator,
        ) else {
            return Err(TestCaseError::fail("sign c_high failed"));
        };

        let Ok(kept_first) = gallery.feature(&c_low) else {
            return Err(TestCaseError::fail("feature c_low failed"));
        };
        let Ok(kept_dup) = gallery.feature(&c_low) else {
            return Err(TestCaseError::fail("feature dup c_low failed"));
        };
        let Ok(kept_upgrade) = gallery.feature(&c_high) else {
            return Err(TestCaseError::fail("feature c_high failed"));
        };
        let Ok(kept_downgrade) = gallery.feature(&c_low) else {
            return Err(TestCaseError::fail("feature downgrade c_low failed"));
        };

        prop_assert!(kept_first);
        prop_assert!(!kept_dup);
        prop_assert!(kept_upgrade);
        prop_assert!(!kept_downgrade);

        let Some(stored) = gallery.collection(&op_hex, &col_name) else {
            return Err(TestCaseError::fail("featured collection missing"));
        };
        let Ok(verified_col) = stored.verify() else {
            return Err(TestCaseError::fail("stored collection verify failed"));
        };
        prop_assert_eq!(verified_col.revision, rev_high);
        prop_assert_eq!(gallery.collections().count(), 1);
    }

    #[test]
    fn prop_search_index_ranking_is_permutation_invariant_and_caps_limit(
        v_exact in 1u64..20,
        v_cat_lo in 1u64..20,
        v_cat_delta in 1u64..20,
        limit in prop::option::of(0usize..=MAX_SEARCH_RESULTS.saturating_add(20)),
    ) {
        let alice = signing_key(41);
        let bob = signing_key(42);
        let v_cat_hi = v_cat_lo.saturating_add(v_cat_delta);

        let Ok(b_exact) = make_bundle(&alice, "puzzle", v_exact, "Name match.", &["arcade"]) else {
            return Err(TestCaseError::fail("export b_exact failed"));
        };
        let Ok(b_cat_lo) = make_bundle(&bob, "tiles", v_cat_lo, "Older category match.", &["puzzle"]) else {
            return Err(TestCaseError::fail("export b_cat_lo failed"));
        };
        let Ok(b_cat_hi) = make_bundle(&bob, "tiles", v_cat_hi, "Newer category match.", &["puzzle"]) else {
            return Err(TestCaseError::fail("export b_cat_hi failed"));
        };
        let Ok(b_desc) = make_bundle(&alice, "memo", 99, "Contains puzzle in description only.", &["art"]) else {
            return Err(TestCaseError::fail("export b_desc failed"));
        };

        let records = vec![
            b_exact.record(),
            b_cat_lo.record(),
            b_cat_hi.record(),
            b_desc.record(),
        ];
        let idx_fwd = SearchIndex::rebuild(records.clone());
        let idx_rev = SearchIndex::rebuild(records.into_iter().rev());

        let q = SearchQuery {
            text: "Puzzle".to_owned(),
            category: None,
            limit,
        };
        let Ok(res_fwd) = idx_fwd.search(&q) else {
            return Err(TestCaseError::fail("idx_fwd search failed"));
        };
        let Ok(res_rev) = idx_rev.search(&q) else {
            return Err(TestCaseError::fail("idx_rev search failed"));
        };
        prop_assert_eq!(&res_fwd, &res_rev);

        let expected_cap = limit.unwrap_or(MAX_SEARCH_RESULTS).min(MAX_SEARCH_RESULTS);
        prop_assert!(res_fwd.len() <= expected_cap);
        if expected_cap == 0 {
            prop_assert!(res_fwd.is_empty());
        } else if expected_cap >= 4 {
            let mut ranked = Vec::with_capacity(res_fwd.len());
            for rec in &res_fwd {
                let Ok(m) = rec.verify() else {
                    return Err(TestCaseError::fail("verify ranked result failed"));
                };
                ranked.push((m.name, m.version));
            }
            prop_assert_eq!(
                ranked,
                vec![
                    ("puzzle".to_owned(), v_exact),
                    ("tiles".to_owned(), v_cat_hi),
                    ("tiles".to_owned(), v_cat_lo),
                    ("memo".to_owned(), 99),
                ]
            );
        }
    }
}

#[test]
fn boundary_active_operator_tombstone_blocks_key_revocation_and_admission_ops() -> Result<(), String>
{
    let author = signing_key(51);
    let operator = signing_key(52);
    let op_hex = key_hex(&operator);

    let bundle = make_bundle(
        &author,
        "locked-game",
        1,
        "Will be tombstoned.",
        &["arcade"],
    )?;
    let hash = bundle.manifest().content_hash.clone();

    let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
    gallery
        .set_admission_config(AdmissionConfig {
            trusted_tombstone_keys: BTreeSet::from([op_hex]),
            response_hours: BTreeMap::new(),
            posture: AdmissionPosture::Open,
        })
        .map_err(|err| format!("set_admission_config failed: {err}"))?;
    gallery
        .publish(&bundle.to_bytes())
        .map_err(|err| format!("publish failed: {err}"))?;

    let tombstone = make_tombstone(
        &operator,
        TombstoneRole::Operator,
        bundle.identity(),
        1,
        ReasonClass::Malware,
    )?;
    let applied = gallery
        .apply_tombstone(tombstone)
        .map_err(|err| format!("apply_tombstone failed: {err}"))?;
    if !applied {
        return Err("expected operator tombstone to be applied".to_owned());
    }

    if !gallery.is_identity_tombstoned(&bundle.identity())
        || gallery.tombstone_for_hash(&hash).is_none()
    {
        return Err("expected active operator tombstone to cover held bundle".to_owned());
    }

    // Revoking the trusted key while it backs an active operator tombstone must fail closed.
    let revoke_err = gallery.set_admission_config(AdmissionConfig::default());
    if !matches!(revoke_err, Err(AdmissionError::Data(_))) {
        return Err(format!(
            "expected AdmissionError::Data on active-key revocation, got {revoke_err:?}"
        ));
    }

    // All admission mutations and republishing must be blocked by the tombstone.
    if !matches!(
        gallery.remove(&hash, ReasonClass::Policy, 10, None),
        Err(AdmissionError::Tombstoned(_))
    ) {
        return Err("expected remove to return AdmissionError::Tombstoned".to_owned());
    }
    if !matches!(
        gallery.refuse(&hash, ReasonClass::Policy, 10, None),
        Err(AdmissionError::Tombstoned(_))
    ) {
        return Err("expected refuse to return AdmissionError::Tombstoned".to_owned());
    }
    if !matches!(gallery.approve(&hash), Err(AdmissionError::Tombstoned(_))) {
        return Err("expected approve to return AdmissionError::Tombstoned".to_owned());
    }
    if !matches!(
        gallery.reinstate(&hash, 20, None),
        Err(AdmissionError::Tombstoned(_))
    ) {
        return Err("expected reinstate to return AdmissionError::Tombstoned".to_owned());
    }
    if !matches!(
        gallery.publish(&bundle.to_bytes()),
        Err(RegistryError::Tombstoned(_))
    ) {
        return Err("expected republish to return RegistryError::Tombstoned".to_owned());
    }
    Ok(())
}

#[test]
fn boundary_query_length_author_page_validation_and_unknown_hash_errors() -> Result<(), String> {
    let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));

    // Exact MAX_QUERY_BYTES succeeds; MAX_QUERY_BYTES + 1 fails with QueryTooLong.
    let exact = gallery
        .search(&SearchQuery {
            text: "a".repeat(MAX_QUERY_BYTES),
            ..SearchQuery::default()
        })
        .map_err(|err| format!("expected MAX_QUERY_BYTES query to succeed, got {err}"))?;
    if !exact.is_empty() {
        return Err("expected empty result set on empty gallery".to_owned());
    }

    let over_len = MAX_QUERY_BYTES.saturating_add(1);
    let over = gallery.search(&SearchQuery {
        text: "a".repeat(over_len),
        ..SearchQuery::default()
    });
    if over != Err(SearchError::QueryTooLong(over_len)) {
        return Err(format!(
            "expected Err(SearchError::QueryTooLong({over_len})), got {over:?}"
        ));
    }

    // Invalid author keys are rejected; canonical unknown key yields empty AuthorPage.
    for bad_key in ["", "not-hex", &"AB".repeat(32)] {
        if !matches!(gallery.author_page(bad_key), Err(OperatorError::AuthorKey)) {
            return Err(format!("expected OperatorError::AuthorKey for {bad_key:?}"));
        }
    }
    let valid_unknown = "cd".repeat(32);
    let page = gallery
        .author_page(&valid_unknown)
        .map_err(|err| format!("expected canonical unknown key to succeed, got {err}"))?;
    if page.author != valid_unknown || !page.records.is_empty() || !page.operator_tags.is_empty() {
        return Err("expected empty AuthorPage for unknown canonical author".to_owned());
    }

    // Unknown content hashes return AdmissionError::NotFound across held-bundle mutations.
    let missing_hash = "0".repeat(64);
    if gallery.remove(&missing_hash, ReasonClass::Spam, 1, None)
        != Err(AdmissionError::NotFound(missing_hash.clone()))
    {
        return Err("expected AdmissionError::NotFound on remove".to_owned());
    }
    if gallery.refuse(&missing_hash, ReasonClass::Spam, 1, None)
        != Err(AdmissionError::NotFound(missing_hash.clone()))
    {
        return Err("expected AdmissionError::NotFound on refuse".to_owned());
    }
    if gallery.approve(&missing_hash) != Err(AdmissionError::NotFound(missing_hash)) {
        return Err("expected AdmissionError::NotFound on approve".to_owned());
    }
    Ok(())
}
