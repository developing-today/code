//! Property-based invariants for `id_worlds::program_gallery` (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_gallery_admission::ReasonClass;
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry, sign_unpublish};
use proptest::prelude::*;

fn key_from_byte(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_bundle(
    author: &SigningKey,
    name: &str,
    version: u64,
    description: &str,
    categories: &[&str],
) -> Result<id_worlds::program_bundle::ProgramBundle, id_worlds::program_bundle::BundleError> {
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
}

fn valid_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,10}".prop_map(String::from)
}

fn valid_category() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("board".to_owned()),
        Just("puzzle".to_owned()),
        Just("arcade".to_owned()),
        Just("art".to_owned()),
        Just("tool".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn search_rejects_queries_exceeding_max_query_bytes(
        extra in 1usize..=64,
        within in 0usize..=MAX_QUERY_BYTES,
    ) {
        let index = SearchIndex::default();

        let too_long = "a".repeat(MAX_QUERY_BYTES.saturating_add(extra));
        let err = index.search(&SearchQuery {
            text: too_long.clone(),
            ..SearchQuery::default()
        });
        prop_assert_eq!(err, Err(SearchError::QueryTooLong(too_long.len())));

        let ok_text = "a".repeat(within);
        let res = index.search(&SearchQuery {
            text: ok_text,
            ..SearchQuery::default()
        });
        prop_assert!(res.is_ok());
    }

    #[test]
    fn search_index_rebuild_is_order_independent_and_idempotent(
        name_a in valid_slug(),
        name_b in valid_slug(),
        ver_a in 1u64..100,
        ver_b in 1u64..100,
        cat_a in valid_category(),
        cat_b in valid_category(),
        query_word in prop_oneof![Just(String::new()), valid_category()],
    ) {
        let alice = key_from_byte(11);
        let bob = key_from_byte(22);

        let Ok(bundle_a) = make_bundle(&alice, &name_a, ver_a, "alpha desc", &[cat_a.as_str()]) else {
            prop_assert!(false, "bundle_a export failed");
            return Ok(());
        };
        let Ok(bundle_b) = make_bundle(&bob, &name_b, ver_b, "beta desc", &[cat_b.as_str()]) else {
            prop_assert!(false, "bundle_b export failed");
            return Ok(());
        };

        let rec_a = bundle_a.record();
        let rec_b = bundle_b.record();

        let idx_ab = SearchIndex::rebuild([rec_a.clone(), rec_b.clone()]);
        let idx_ba = SearchIndex::rebuild([rec_b.clone(), rec_a.clone()]);
        let mut idx_inc = SearchIndex::default();
        prop_assert!(idx_inc.insert(rec_a.clone()));
        prop_assert!(idx_inc.insert(rec_b.clone()));
        prop_assert!(idx_inc.insert(rec_a.clone()));

        prop_assert_eq!(idx_ab.len(), idx_ba.len());
        prop_assert_eq!(idx_ab.len(), idx_inc.len());
        prop_assert!(!idx_ab.is_empty());

        let q = SearchQuery {
            text: query_word,
            ..SearchQuery::default()
        };
        let Ok(hits_ab) = idx_ab.search(&q) else {
            prop_assert!(false, "idx_ab search failed");
            return Ok(());
        };
        let Ok(hits_ba) = idx_ba.search(&q) else {
            prop_assert!(false, "idx_ba search failed");
            return Ok(());
        };
        let Ok(hits_inc) = idx_inc.search(&q) else {
            prop_assert!(false, "idx_inc search failed");
            return Ok(());
        };
        prop_assert_eq!(&hits_ab, &hits_ba);
        prop_assert_eq!(&hits_ab, &hits_inc);
    }

    #[test]
    fn search_respects_limit_cap_and_category_filter(
        limit_opt in prop::option::of(0usize..=(MAX_SEARCH_RESULTS.saturating_add(25))),
        wanted_cat in valid_category(),
        ver in 1u64..50,
    ) {
        let alice = key_from_byte(33);
        let Ok(b1) = make_bundle(&alice, "alpha", ver, "first board", &["board"]) else {
            prop_assert!(false, "b1 export failed");
            return Ok(());
        };
        let Ok(b2) = make_bundle(&alice, "beta", ver.saturating_add(1), "second puzzle", &["puzzle"]) else {
            prop_assert!(false, "b2 export failed");
            return Ok(());
        };
        let Ok(b3) = make_bundle(&alice, "gamma", ver.saturating_add(2), "third arcade", &["arcade"]) else {
            prop_assert!(false, "b3 export failed");
            return Ok(());
        };

        let index = SearchIndex::rebuild([b1.record(), b2.record(), b3.record()]);
        let q = SearchQuery {
            text: String::new(),
            category: Some(wanted_cat.clone()),
            limit: limit_opt,
        };
        let Ok(hits) = index.search(&q) else {
            prop_assert!(false, "category search failed");
            return Ok(());
        };

        let cap = limit_opt
            .unwrap_or(MAX_SEARCH_RESULTS)
            .min(MAX_SEARCH_RESULTS);
        prop_assert!(hits.len() <= cap);
        for rec in &hits {
            let Ok(manifest) = rec.verify() else {
                prop_assert!(false, "returned record failed verify");
                return Ok(());
            };
            prop_assert!(manifest.categories.contains(&wanted_cat));
        }
    }

    #[test]
    fn gallery_remove_reinstate_and_unpublish_keep_index_in_sync(
        name in valid_slug(),
        version in 1u64..1000,
        cat in valid_category(),
        at_ts in 1u64..1_000_000,
        reason_idx in 0usize..ReasonClass::ALL.len(),
        seed in 1u8..=200,
    ) {
        let author = key_from_byte(seed);
        let Ok(bundle) = make_bundle(&author, &name, version, "gallery sync test", &[cat.as_str()]) else {
            prop_assert!(false, "bundle export failed");
            return Ok(());
        };
        let hash = bundle.identity().content_hash;
        let reason = ReasonClass::ALL[reason_idx];

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        prop_assert!(gallery.publish(&bundle.to_bytes()).is_ok());
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.fetch(&hash).is_some());
        prop_assert_eq!(gallery.index().len(), 1);
        prop_assert!(gallery.unlisted_by(&hash).is_none());

        prop_assert!(gallery.remove(&hash, reason, at_ts, Some("audit hide".to_owned())).is_ok());
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.fetch(&hash).is_none());
        prop_assert_eq!(gallery.index().len(), 0);
        prop_assert!(gallery.unlisted_by(&hash).is_some());
        prop_assert!(gallery.list(&ListQuery::default()).is_empty());

        prop_assert!(gallery.reinstate(&hash, at_ts.saturating_add(1), None).is_ok());
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.fetch(&hash).is_some());
        prop_assert_eq!(gallery.index().len(), 1);
        prop_assert!(gallery.unlisted_by(&hash).is_none());

        let sig = sign_unpublish(&hash, &author);
        prop_assert!(gallery.unpublish(&hash, &sig).is_ok());
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.fetch(&hash).is_none());
        prop_assert_eq!(gallery.index().len(), 0);

        gallery.rebuild_index();
        prop_assert_eq!(gallery.index().len(), 0);
    }
}
