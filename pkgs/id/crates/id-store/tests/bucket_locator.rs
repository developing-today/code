//! Canonical content ID vs. encrypted object locator (slice
//! C9136-01, issue #10155; design part C §#9136 shared bucket).
//!
//! Oracle: **invariant** — the canonical ContentId remains unchanged
//! while the physical locator may be tenant-opaque; an untrusted
//! co-tenant receives ciphertext only and cannot resolve another
//! tenant's locator. The final test checks the book against an
//! independent tenant/locator model through a deterministic
//! interleaving of puts, fetches, resolutions, and rotations.
//!
//! The graph/store modules are not exported yet (slice 9110-09), so
//! this test includes `src/bucket_locator.rs` by path, as with
//! `graph_index`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/bucket_locator.rs"]
#[allow(dead_code, unreachable_pub)]
mod bucket_locator;

use std::collections::BTreeMap;

use bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};

fn content(n: u8) -> [u8; 32] {
    [n; 32]
}

fn key(n: u8) -> BucketKey {
    BucketKey::from_bytes([n; 32])
}

fn book_with_two_tenants() -> LocatorBook {
    let mut book = LocatorBook::new();
    book.register_tenant(1, key(11));
    book.register_tenant(2, key(22));
    book
}

#[test]
fn owner_roundtrip_and_locator_is_not_the_content_id() {
    let mut book = book_with_two_tenants();
    let locator = book.put(1, content(7), b"hello bucket").expect("put");
    // The locator is opaque: it is not the content ID, and the
    // owner's own resolution maps it back to the canonical ID.
    assert_ne!(locator.as_bytes(), &content(7));
    assert_eq!(book.resolve(1, &locator), Ok(content(7)));
    assert_eq!(
        book.fetch(1, 1, &content(7)),
        Ok(Fetched::Plaintext(b"hello bucket".to_vec()))
    );
}

#[test]
fn same_content_has_unrelated_locators_across_tenants() {
    let mut book = book_with_two_tenants();
    let locator_a = book.put(1, content(7), b"same content").expect("put");
    let locator_b = book.put(2, content(7), b"same content").expect("put");
    assert_ne!(locator_a, locator_b);
    // Each resolves only in its own namespace.
    assert_eq!(book.resolve(1, &locator_a), Ok(content(7)));
    assert_eq!(book.resolve(2, &locator_b), Ok(content(7)));
}

#[test]
fn cotenant_cannot_resolve_a_foreign_locator() {
    let mut book = book_with_two_tenants();
    let locator_a = book.put(1, content(7), b"tenant one data").expect("put");
    // Tenant 2 holds the exact locator bytes — resolution still
    // refuses: the broker check is namespace-scoped, not
    // possession-scoped.
    assert_eq!(
        book.resolve(2, &locator_a),
        Err(LocatorError::ForeignLocator)
    );
}

#[test]
fn cotenant_receives_ciphertext_only() {
    let mut book = book_with_two_tenants();
    book.put(1, content(7), b"tenant one data").expect("put");
    let fetched = book.fetch(2, 1, &content(7)).expect("fetch");
    let Fetched::CiphertextOnly(ciphertext) = fetched else {
        panic!("co-tenant must receive ciphertext only");
    };
    assert_ne!(ciphertext, b"tenant one data".to_vec());
    // And the ciphertext is exactly what the bucket stores: the
    // owner still decrypts it to the original plaintext.
    assert_eq!(
        book.fetch(1, 1, &content(7)),
        Ok(Fetched::Plaintext(b"tenant one data".to_vec()))
    );
}

#[test]
fn rotation_moves_locators_and_never_content_ids() {
    let mut book = book_with_two_tenants();
    let before = book.put(1, content(7), b"rotatable").expect("put");
    let epoch = book.rotate_key(1, key(33)).expect("rotate");
    assert_eq!(epoch, 1);
    // The old locator is dead, the new one differs, and both facts
    // are about locators only: the content ID the new locator
    // resolves to is byte-for-byte the original canonical ID.
    assert_eq!(book.resolve(1, &before), Err(LocatorError::ForeignLocator));
    let after = book.locator_for(1, &content(7)).expect("locator");
    assert_ne!(before, after);
    assert_eq!(book.resolve(1, &after), Ok(content(7)));
    // Owner data survives the rotation.
    assert_eq!(
        book.fetch(1, 1, &content(7)),
        Ok(Fetched::Plaintext(b"rotatable".to_vec()))
    );
}

/// Independent model: for each tenant, the set of content IDs it
/// holds and its current epoch. The model knows nothing about
/// locators; it predicts only which resolutions and fetches are
/// legitimate, and the invariant that content IDs never change.
#[derive(Default)]
struct Model {
    holds: BTreeMap<u64, BTreeMap<u8, Vec<u8>>>,
    epochs: BTreeMap<u64, u64>,
}

#[test]
fn model_interleaving_matches_oracle() {
    let mut book = book_with_two_tenants();
    let mut model = Model::default();
    model.holds.insert(1, BTreeMap::new());
    model.holds.insert(2, BTreeMap::new());
    model.epochs.insert(1, 0);
    model.epochs.insert(2, 0);
    let mut state: u64 = 0x0322_1015_5;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as u32
    };
    // Locators captured per (tenant, content) to attempt resolutions.
    let mut seen_locators: BTreeMap<(u64, u8), bucket_locator::Locator> = BTreeMap::new();
    for step in 0..200 {
        let tenant = u64::from(next() % 2) + 1;
        let other = if tenant == 1 { 2 } else { 1 };
        let item = (next() % 5) as u8;
        match next() % 4 {
            0 => {
                let payload = vec![item; 8];
                let locator = book.put(tenant, content(item), &payload).expect("put");
                model
                    .holds
                    .get_mut(&tenant)
                    .expect("tenant")
                    .insert(item, payload);
                seen_locators.insert((tenant, item), locator);
            }
            1 => {
                // Cross-tenant resolution of a captured locator must
                // always refuse; own resolution must agree with the
                // model's holds and the current epoch's locator.
                if let Some(locator) = seen_locators.get(&(tenant, item)).copied() {
                    assert_eq!(
                        book.resolve(other, &locator),
                        Err(LocatorError::ForeignLocator),
                        "step {step}: co-tenant resolved a foreign locator"
                    );
                    let current = book.locator_for(tenant, &content(item));
                    if model.holds[&tenant].contains_key(&item) {
                        let current = current.expect("locator");
                        assert_eq!(book.resolve(tenant, &current), Ok(content(item)));
                    }
                }
            }
            2 => {
                // Fetch semantics follow the model's holds exactly.
                match book.fetch(other, tenant, &content(item)) {
                    Ok(Fetched::CiphertextOnly(_)) => {
                        assert!(model.holds[&tenant].contains_key(&item), "step {step}");
                    }
                    Err(LocatorError::UnknownContent(_)) => {
                        assert!(!model.holds[&tenant].contains_key(&item), "step {step}");
                    }
                    other_result => panic!("step {step}: unexpected fetch result {other_result:?}"),
                }
                if let Some(payload) = model.holds[&tenant].get(&item) {
                    assert_eq!(
                        book.fetch(tenant, tenant, &content(item)),
                        Ok(Fetched::Plaintext(payload.clone())),
                        "step {step}: owner fetch disagrees with the model"
                    );
                }
            }
            _ => {
                let new_key = key((next() % 250) as u8);
                let epoch = book.rotate_key(tenant, new_key).expect("rotate");
                let model_epoch = model.epochs.get_mut(&tenant).expect("epoch");
                *model_epoch += 1;
                assert_eq!(epoch, *model_epoch, "step {step}: epoch diverged");
                // Rotation invalidates every previously captured
                // locator of this tenant.
                for ((locator_tenant, _), locator) in &seen_locators {
                    if *locator_tenant == tenant {
                        assert_eq!(
                            book.resolve(tenant, locator),
                            Err(LocatorError::ForeignLocator),
                            "step {step}: pre-rotation locator still resolves"
                        );
                    }
                }
            }
        }
    }
}
