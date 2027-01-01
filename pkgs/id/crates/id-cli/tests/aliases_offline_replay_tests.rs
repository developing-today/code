//! Offline-replay verification and defensive threat-model tests for `id_cli::aliases`.
//!
//! Refs #160, Refs #1422

use std::collections::BTreeMap;

use id_cli::aliases::{ALIAS_NAME, Alias, Named, Object, Shown, aliases_of, rows};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;

fn make_claim(id_seed: u8, author_seed: u8, subject: Hash, name: &str, value: Option<&str>) -> Claim {
    Claim {
        id: Hash::digest([id_seed]),
        author: [author_seed; 32],
        subject,
        name: name.to_owned(),
        value: value.map(str::to_owned),
        scope: TagScope::Shared,
    }
}

fn named(subject: Hash, name: &str) -> Named {
    Named {
        subject,
        name: name.to_owned(),
    }
}

#[test]
fn duplicate_claim_replay_without_dedup_flips_only_to_contested() {
    let subject = Hash::digest(b"subject-dup");
    let single = make_claim(1, 10, subject, ALIAS_NAME, Some("Ops"));

    // Single delivery shows Shown::Only.
    let once = rows(
        &[named(subject, "ops")],
        std::slice::from_ref(&single),
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    assert_eq!(once.len(), 1);
    assert_eq!(
        once[0].shown,
        Shown::Only(Alias {
            claim: single.id,
            text: "Ops".to_owned(),
            author: single.author,
        })
    );

    // Documents current non-deduplicating behavior: replaying the identical
    // Claim event twice flips Shown::Only into Shown::Contested.
    let replayed = [single.clone(), single];
    let twice = rows(
        &[named(subject, "ops")],
        &replayed,
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    assert_eq!(twice.len(), 1);
    assert_eq!(twice[0].shown, Shown::Contested);
    assert_eq!(twice[0].aliases.len(), 2);
}

#[test]
fn identical_text_from_two_authors_marks_contested_without_silent_pick() {
    let subject = Hash::digest(b"subject-same-text");
    let claims = [
        make_claim(1, 1, subject, ALIAS_NAME, Some("Core")),
        make_claim(2, 2, subject, ALIAS_NAME, Some("Core")),
    ];

    let view = rows(
        &[named(subject, "core")],
        &claims,
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].shown, Shown::Contested);
    assert_eq!(view[0].aliases.len(), 2);
    assert_eq!(view[0].aliases[0].author, [1; 32]);
    assert_eq!(view[0].aliases[1].author, [2; 32]);
}

#[test]
fn empty_and_whitespace_pet_names_and_primaries_shadow_valid_claims() {
    let subject = Hash::digest(b"subject-blank-override");
    let claims = [make_claim(1, 1, subject, ALIAS_NAME, Some("Legit"))];

    // Documents current behavior: unlike aliases_of(), rows() does not filter
    // empty or whitespace-only pet_names or primary_aliases.
    let blank_primary = BTreeMap::from([(Object::Group(subject), "   ".to_owned())]);
    let view_primary = rows(
        &[named(subject, "group")],
        &claims,
        &blank_primary,
        &BTreeMap::new(),
    );
    assert_eq!(view_primary[0].shown, Shown::Primary("   ".to_owned()));
    assert_eq!(view_primary[0].aliases.len(), 1);

    let empty_pet = BTreeMap::from([(subject, String::new())]);
    let view_pet = rows(
        &[named(subject, "group")],
        &claims,
        &blank_primary,
        &empty_pet,
    );
    assert_eq!(view_pet[0].shown, Shown::PetName(String::new()));
}

#[test]
fn user_object_primary_aliases_are_ignored_by_rows() {
    let user_key = [0x42u8; 32];
    let subject = Hash::from_bytes(user_key);
    let claims = [make_claim(1, 9, subject, ALIAS_NAME, Some("Alice"))];
    let primaries = BTreeMap::from([(Object::User(user_key), "server-alice".to_owned())]);

    let view = rows(
        &[named(subject, "alice")],
        &claims,
        &primaries,
        &BTreeMap::new(),
    );
    assert_eq!(view.len(), 1);
    assert_eq!(
        view[0].shown,
        Shown::Only(Alias {
            claim: claims[0].id,
            text: "Alice".to_owned(),
            author: [9; 32],
        })
    );
}

#[test]
fn unicode_whitespace_only_claims_are_filtered_while_padded_text_is_preserved() {
    let subject = Hash::digest(b"subject-unicode");
    let claims = [
        make_claim(1, 1, subject, ALIAS_NAME, Some("\u{00A0}\u{2003}")),
        make_claim(2, 2, subject, ALIAS_NAME, Some("\r\n\t ")),
        make_claim(3, 3, subject, ALIAS_NAME, Some("\u{00A0}Ann\u{00A0}")),
    ];

    let found = aliases_of(&claims, &subject);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].claim, claims[2].id);
    assert_eq!(found[0].text, "\u{00A0}Ann\u{00A0}");
}

#[test]
fn case_sensitive_tag_name_matching_rejects_alias_variants() {
    let subject = Hash::digest(b"subject-case");
    let claims = [
        make_claim(1, 1, subject, "ALIAS", Some("Upper")),
        make_claim(2, 2, subject, "Alias", Some("Title")),
        make_claim(3, 3, subject, "alias ", Some("Trailing")),
        make_claim(4, 4, subject, " alias", Some("Leading")),
    ];

    assert!(aliases_of(&claims, &subject).is_empty());
}

#[test]
fn claim_order_is_preserved_verbatim_while_contested_is_order_invariant() {
    let subject = Hash::digest(b"subject-order");
    let claim_a = make_claim(1, 1, subject, ALIAS_NAME, Some("Alpha"));
    let claim_b = make_claim(2, 2, subject, ALIAS_NAME, Some("Beta"));

    let forward = rows(
        &[named(subject, "s")],
        &[claim_a.clone(), claim_b.clone()],
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    let reversed = rows(
        &[named(subject, "s")],
        &[claim_b, claim_a],
        &BTreeMap::new(),
        &BTreeMap::new(),
    );

    assert_eq!(forward[0].shown, Shown::Contested);
    assert_eq!(reversed[0].shown, Shown::Contested);
    assert_eq!(forward[0].aliases[0].text, "Alpha");
    assert_eq!(forward[0].aliases[1].text, "Beta");
    assert_eq!(reversed[0].aliases[0].text, "Beta");
    assert_eq!(reversed[0].aliases[1].text, "Alpha");
}

#[test]
fn near_collision_at_last_hex_nibble_extends_prefix_to_full_64_chars() {
    let mut bytes_a = [0xaa; 32];
    let mut bytes_b = [0xaa; 32];
    bytes_a[31] = 0xa1;
    bytes_b[31] = 0xa2;
    let hash_a = Hash::from_bytes(bytes_a);
    let hash_b = Hash::from_bytes(bytes_b);
    let distinct = Hash::from_bytes([0x11; 32]);

    let view = rows(
        &[
            named(hash_a, "a"),
            named(hash_b, "b"),
            named(distinct, "c"),
        ],
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    assert_eq!(view.len(), 3);
    assert_eq!(view[0].prefix.len(), 64);
    assert_eq!(view[1].prefix.len(), 64);
    assert_eq!(view[0].prefix, hash_a.to_hex());
    assert_eq!(view[1].prefix, hash_b.to_hex());
    assert_eq!(view[2].prefix.len(), 7);
}

#[test]
fn empty_named_slice_returns_empty_rows() {
    let subject = Hash::digest(b"unused");
    let claims = [make_claim(1, 1, subject, ALIAS_NAME, Some("Unused"))];
    let view = rows(&[], &claims, &BTreeMap::new(), &BTreeMap::new());
    assert!(view.is_empty());
}
