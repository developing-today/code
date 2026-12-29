#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Cross-module property-based tests for `id_store::opaque_accounts` and
//! `id_store::identity`.
//!
//! Producer batch: `id-store-xmod-opaque-accounts-identity-20261225-154857-v1` (Refs #4405).

use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use id_store::opaque_accounts::OpaqueAccountStore;
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const RAW_ACCOUNTS_TABLE: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_opaque_accounts_v1");

fn chain_ext(kind: &str) -> ChainExt {
    ChainExt {
        kind: kind.to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn signed_event(key: &SigningKey, seq: u32, backlink: Option<Hash>, kind: &str) -> Event {
    sign(key, seq, backlink, None, chain_ext(kind)).expect("signing valid event succeeds")
}

fn author_of(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn arb_account_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_record() -> impl Strategy<Value = OpaqueAccountRecord> {
    (
        proptest::collection::vec(any::<u8>(), 0..=128),
        proptest::collection::vec(any::<u8>(), 0..=128),
    )
        .prop_map(|(password_file, wrapped_id_key)| OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_opaque_account_store_roundtrip_overwrite_and_reopen(
        name_a in arb_account_name(),
        rec1 in arb_record(),
        rec2 in arb_record(),
    ) {
        let dir = tempdir().expect("create tempdir");
        let path = dir.path().join("opaque.redb");
        let acct_a = AuthAccount::opaque(&name_a).expect("valid opaque account");
        let acct_other = AuthAccount::opaque(&format!("{name_a}-other"))
            .expect("valid distinct opaque account");

        {
            let db = Arc::new(Database::create(&path).expect("create redb"));
            let store = OpaqueAccountStore::new(db).expect("init store");
            prop_assert_eq!(store.record(&acct_a).expect("initial lookup"), None);

            store.put(&acct_a, &rec1).expect("put rec1");
            prop_assert_eq!(store.record(&acct_a).expect("read rec1"), Some(rec1));

            store.put(&acct_a, &rec2).expect("overwrite with rec2");
            prop_assert_eq!(store.record(&acct_a).expect("read rec2"), Some(rec2.clone()));
            prop_assert_eq!(store.record(&acct_other).expect("other absent"), None);
        }

        let reopened_db = Arc::new(Database::open(&path).expect("reopen redb"));
        let reopened = OpaqueAccountStore::new(reopened_db).expect("reopen store");
        prop_assert_eq!(reopened.record(&acct_a).expect("read after reopen"), Some(rec2));
        prop_assert_eq!(reopened.record(&acct_other).expect("other still absent"), None);
    }

    #[test]
    fn prop_opaque_account_store_rejects_oidc_and_corrupt_table_rows(
        sub in "[a-z0-9]{1,16}",
        name in arb_account_name(),
        rec in arb_record(),
        short_bytes in proptest::collection::vec(any::<u8>(), 0..4),
        declared_len in 1u32..=256,
        tail_bytes in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let dir = tempdir().expect("create tempdir");
        let path = dir.path().join("opaque-corrupt.redb");
        let db = Arc::new(Database::create(&path).expect("create redb"));
        let store = OpaqueAccountStore::new(Arc::clone(&db)).expect("init store");

        // OIDC accounts are always rejected for both put and record.
        let oidc = AuthAccount::oidc("https://accounts.example.com", &sub)
            .expect("valid oidc account");
        prop_assert!(store.put(&oidc, &rec).is_err());
        prop_assert!(store.record(&oidc).is_err());

        // Inject a record shorter than the 4-byte length header.
        let acct = AuthAccount::opaque(&name).expect("valid opaque account");
        {
            let tx = db.begin_write().expect("begin write");
            {
                let mut table = tx.open_table(RAW_ACCOUNTS_TABLE).expect("open table");
                table
                    .insert(name.as_str(), short_bytes.as_slice())
                    .expect("insert short bytes");
            }
            tx.commit().expect("commit short bytes");
        }
        prop_assert!(store.record(&acct).is_err());

        // Inject a record whose declared password_file length exceeds remaining payload.
        let truncated_tail_len = tail_bytes.len().min(usize::try_from(declared_len - 1).expect("fits usize"));
        let mut corrupt_payload = Vec::with_capacity(4 + truncated_tail_len);
        corrupt_payload.extend_from_slice(&declared_len.to_be_bytes());
        corrupt_payload.extend_from_slice(&tail_bytes[..truncated_tail_len]);
        {
            let tx = db.begin_write().expect("begin write");
            {
                let mut table = tx.open_table(RAW_ACCOUNTS_TABLE).expect("open table");
                table
                    .insert(name.as_str(), corrupt_payload.as_slice())
                    .expect("insert truncated payload");
            }
            tx.commit().expect("commit truncated payload");
        }
        prop_assert!(store.record(&acct).is_err());
    }

    #[test]
    fn prop_cross_module_opaque_account_bound_to_identity_subject(
        key_bytes in any::<[u8; 32]>(),
        password_file in proptest::collection::vec(any::<u8>(), 1..=64),
        display_name in proptest::option::of("[A-Za-z][A-Za-z0-9 _-]{0,16}"),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let author = author_of(&key);
        let pseudo = pseudonym(&author);
        let id_ev = signed_event(&key, 0, None, IDENTITY_KIND);
        let resolved = resolve_subject(&[id_ev.clone()], &author)
            .expect("single identity event resolves subject");
        prop_assert_eq!(resolved.source, SubjectSource::IdentityEvent);
        prop_assert_eq!(resolved.subject, id_ev.id);

        let acct = AuthAccount::opaque(&pseudo).expect("pseudonym is a valid opaque account id");
        let rec = OpaqueAccountRecord {
            password_file,
            wrapped_id_key: resolved.subject.as_bytes().to_vec(),
        };

        let dir = tempdir().expect("create tempdir");
        let path = dir.path().join("xmod-opaque-id.redb");
        {
            let store = OpaqueAccountStore::new(Arc::new(
                Database::create(&path).expect("create redb"),
            ))
            .expect("init store");
            store.put(&acct, &rec).expect("store bound account record");
        }

        let reopened = OpaqueAccountStore::new(Arc::new(
            Database::open(&path).expect("reopen redb"),
        ))
        .expect("reopen store");
        let loaded = reopened
            .record(&acct)
            .expect("read bound record")
            .expect("bound record persists");
        prop_assert_eq!(&loaded, &rec);
        prop_assert_eq!(loaded.wrapped_id_key.as_slice(), &resolved.subject.as_bytes()[..]);

        let shown = display_identity(&author, display_name.as_deref());
        match display_name.as_deref() {
            Some(n) if !n.is_empty() => prop_assert_eq!(shown, n),
            _ => prop_assert_eq!(shown, pseudo),
        }
    }
}

proptest! {
    #[test]
    fn prop_identity_pseudonym_display_and_age_invariants(
        author in any::<[u8; 32]>(),
        tail_flip_idx in 5usize..32,
        head_flip_idx in 0usize..5,
        name in proptest::option::of(".{0,24}"),
        first_seen_ms in any::<Option<u64>>(),
        now_ms in any::<u64>(),
    ) {
        let p = pseudonym(&author);
        prop_assert!(p.starts_with("user-"));
        prop_assert_eq!(p.len(), 15);
        prop_assert!(p[5..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        // Pseudonym depends strictly on the first 5 bytes of the key.
        let mut tail_mutated = author;
        tail_mutated[tail_flip_idx] ^= 0xFF;
        prop_assert_eq!(&pseudonym(&tail_mutated), &p);

        let mut head_mutated = author;
        head_mutated[head_flip_idx] ^= 0xFF;
        prop_assert_ne!(&pseudonym(&head_mutated), &p);

        // Display identity falls back to pseudonym for None or empty string.
        let shown = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(s) if !s.is_empty() => prop_assert_eq!(shown, s),
            _ => prop_assert_eq!(shown, p),
        }

        // Age lower bound never underflows and matches checked_sub.
        let age = age_lower_bound_ms(first_seen_ms, now_ms);
        prop_assert_eq!(age, first_seen_ms.and_then(|seen| now_ms.checked_sub(seen)));
        if let Some(seen) = first_seen_ms {
            if seen > now_ms {
                prop_assert_eq!(age, None);
            } else {
                prop_assert_eq!(age, Some(now_ms - seen));
            }
        }
    }

    #[test]
    fn prop_identity_event_extraction_and_kind_predicate(
        key_bytes in any::<[u8; 32]>(),
        // `chain::sign` rejects empty kinds with `KindLength(0)`
        // (chain.rs `ChainExt::validate`: kind must be 1..=64 bytes),
        // so a signable kind is at least one character long.
        kind in prop_oneof![Just(IDENTITY_KIND.to_owned()), "[a-z_-]{1,16}"],
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ev = signed_event(&key, 0, None, &kind);
        let is_id = is_identity_kind(&kind);
        prop_assert_eq!(is_id, kind == IDENTITY_KIND);

        let extracted = IdentityEvent::from_event(&ev);
        if is_id {
            let id_ev = extracted.expect("identity kind must extract");
            prop_assert_eq!(id_ev.id, ev.id);
            prop_assert_eq!(id_ev.author, author_of(&key));
        } else {
            prop_assert_eq!(extracted, None);
        }
    }

    #[test]
    fn prop_resolve_subject_permutation_invariance_and_fallback(
        key_bytes in any::<[u8; 32]>(),
        identity_mask in proptest::collection::vec(any::<bool>(), 1..=6),
        rotate_by in 0usize..12,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let author = author_of(&key);
        let mut foreign_bytes = key_bytes;
        foreign_bytes[0] ^= 0x01;
        let foreign_key = SigningKey::from_bytes(&foreign_bytes);
        let foreign_author = author_of(&foreign_key);

        let mut chain = Vec::with_capacity(identity_mask.len());
        let mut prev_id = None;
        for (idx, &is_id) in identity_mask.iter().enumerate() {
            let seq = u32::try_from(idx).expect("small index fits u32");
            let kind = if is_id { IDENTITY_KIND } else { "message" };
            let ev = signed_event(&key, seq, prev_id, kind);
            prev_id = Some(ev.id);
            chain.push(ev);
        }

        // Mix in a foreign author's identity event at seq 0, then rotate & reverse.
        let foreign_ev = signed_event(&foreign_key, 0, None, IDENTITY_KIND);
        let mut mixed = chain.clone();
        mixed.push(foreign_ev);
        let rot = rotate_by % mixed.len();
        mixed.rotate_left(rot);
        let mut reversed = mixed.clone();
        reversed.reverse();

        let r_forward = resolve_subject(&mixed, &author).expect("non-empty author chain resolves");
        let r_reverse = resolve_subject(&reversed, &author).expect("reversed chain resolves");
        prop_assert_eq!(r_forward, r_reverse);

        if let Some(first_id_pos) = identity_mask.iter().position(|&b| b) {
            prop_assert_eq!(r_forward.source, SubjectSource::IdentityEvent);
            prop_assert_eq!(r_forward.subject, chain[first_id_pos].id);
        } else {
            prop_assert_eq!(r_forward.source, SubjectSource::EarliestEvent);
            prop_assert_eq!(r_forward.subject, chain[0].id);
        }

        // Foreign author resolves strictly to its own identity event, and absent author returns None.
        let r_foreign = resolve_subject(&mixed, &foreign_author).expect("foreign resolves");
        prop_assert_eq!(r_foreign.source, SubjectSource::IdentityEvent);
        prop_assert_eq!(resolve_subject(&chain, &foreign_author), None);
    }
}
