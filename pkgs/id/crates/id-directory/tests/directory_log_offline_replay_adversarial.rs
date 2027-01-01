//! Offline-replay adversarial tests for `id_directory::directory_log`.
//!
//! Exercises Lamport counter monotonicity and `u64::MAX` overflow fail-closed
//! behavior, cryptographic signature/hash tamper and non-canonical Ed25519
//! malleability rejection, JSONL crash-truncation / malformed / unverified /
//! unknown-field classification in `load`, set-union merge algebraic laws under
//! duplicate replay, and deterministic `apply` convergence with refusals.

#![allow(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_core::test_forgeries::{IDENTITY_KEY, identity_forgery, with_non_canonical_s};
use id_directory::directory::{Directory, DirectoryEntry};
use id_directory::directory_log::{Log, LogRecord, SkipReason, apply, load, merge, to_jsonl};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pub_hex(seed: u8) -> String {
    hex_encode(&key(seed).verifying_key().to_bytes())
}

fn account_keyed(seed: u8, name: &str) -> DirectoryEntry {
    DirectoryEntry::AccountKeyed {
        id: pub_hex(seed),
        name: name.to_owned(),
    }
}

#[test]
fn offline_replay_lamport_overflow_and_monotonic_append_ordering() {
    let mut log = Log::default();
    assert!(log.is_empty());
    assert_eq!(log.highest_lamport(), 0);

    let r1 = log
        .append(&key(1), account_keyed(1, "alice"))
        .expect("append lamport 1");
    let r2 = log
        .append(&key(2), account_keyed(2, "bob"))
        .expect("append lamport 2");
    assert_eq!(r1.lamport, 1);
    assert_eq!(r2.lamport, 2);
    assert_eq!(log.highest_lamport(), 2);
    assert_eq!(log.len(), 2);

    // Inserting a verified record at u64::MAX pins highest_lamport and forces
    // subsequent appends to fail closed with overflow without mutating the log.
    let pinned = LogRecord::sign(&key(3), u64::MAX, account_keyed(3, "carol"))
        .expect("sign max lamport record");
    assert!(log.insert(pinned).expect("insert max lamport record"));
    assert_eq!(log.highest_lamport(), u64::MAX);
    assert_eq!(log.len(), 3);

    let err = log
        .append(&key(1), DirectoryEntry::AccountVerified { id: pub_hex(1) })
        .expect_err("append past u64::MAX must fail closed");
    assert!(format!("{err:#}").contains("overflow"));
    assert_eq!(log.len(), 3);
}

#[test]
fn offline_replay_verify_rejects_tamper_wrong_signer_and_ed25519_malleability() {
    let valid = LogRecord::sign(&key(1), 1, account_keyed(1, "alice")).expect("sign valid");
    assert!(valid.verify().is_ok());

    // 1. Content tamper (entry mutated after signing)
    let mut content_tampered = valid.clone();
    content_tampered.entry = account_keyed(1, "mallory");
    assert!(content_tampered.verify().is_err());

    // 2. Hash tamper
    let mut hash_tampered = valid.clone();
    hash_tampered.hash = hex_encode(&[0xAA_u8; 32]);
    assert!(hash_tampered.verify().is_err());

    // 3. Lamport counter tamper
    let mut lamport_tampered = valid.clone();
    lamport_tampered.lamport = 2;
    assert!(lamport_tampered.verify().is_err());

    // 4. Wrong author key (valid signature from key(1), claimed author key(2))
    let mut wrong_author = valid.clone();
    wrong_author.author = pub_hex(2);
    assert!(wrong_author.verify().is_err());

    // 5. Malformed hex lengths for author and signature
    let mut short_author = valid.clone();
    short_author.author = "deadbeef".to_owned();
    assert!(short_author.verify().is_err());

    let mut short_sig = valid.clone();
    short_sig.signature = "deadbeef".to_owned();
    assert!(short_sig.verify().is_err());

    // 6. Non-canonical Ed25519 S scalar malleability rejected by verify_strict
    let sig_bytes: [u8; 64] = hex_to_fixed_64(&valid.signature);
    let malleable = with_non_canonical_s(sig_bytes);
    let mut malleable_rec = valid.clone();
    malleable_rec.signature = hex_encode(&malleable);
    assert!(malleable_rec.verify().is_err());

    // 7. Small-order / identity-point forgery rejected by verify_strict
    let mut forged = valid.clone();
    forged.author = hex_encode(&IDENTITY_KEY);
    forged.signature = hex_encode(&identity_forgery());
    assert!(forged.verify().is_err());

    // None of the invalid records may enter a Log.
    let mut log = Log::default();
    for bad in [
        content_tampered,
        hash_tampered,
        lamport_tampered,
        wrong_author,
        short_author,
        short_sig,
        malleable_rec,
        forged,
    ] {
        assert!(log.insert(bad).is_err());
    }
    assert!(log.is_empty());
}

fn hex_to_fixed_64(hex_str: &str) -> [u8; 64] {
    assert_eq!(hex_str.len(), 128);
    let mut out = [0_u8; 64];
    for (idx, chunk) in hex_str.as_bytes().chunks_exact(2).enumerate() {
        let hi = hex_nibble(chunk[0]).expect("unexpected hex byte");
        let lo = hex_nibble(chunk[1]).expect("unexpected hex byte");
        out[idx] = (hi << 4) | lo;
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[test]
fn offline_replay_load_classifies_truncated_malformed_unverified_and_unknown_fields() {
    let r1 = LogRecord::sign(&key(1), 1, account_keyed(1, "alice")).expect("r1");
    let r2 = LogRecord::sign(&key(2), 2, account_keyed(2, "bob")).expect("r2");
    let mut tampered = r2.clone();
    tampered.signature = hex_encode(&[0x55_u8; 64]);

    let r1_json = serde_json::to_string(&r1).expect("r1 json");
    let r2_json = serde_json::to_string(&r2).expect("r2 json");
    let tampered_json = serde_json::to_string(&tampered).expect("tampered json");
    // The extra field must land at the record's top level, where
    // #[serde(deny_unknown_fields)] applies; inserting at the first '}'
    // would put it inside the entry payload, which tolerates it.
    let unknown_field_json = {
        let pos = r1_json.rfind('}').expect("record json ends with a brace");
        format!("{},\"extra_field\":1}}", &r1_json[..pos])
    };

    // Line 1: valid r1
    // Line 2: mid-file malformed JSON
    // Line 3: unknown field rejected by #[serde(deny_unknown_fields)] -> Malformed
    // Line 4: structurally valid but tampered signature -> Unverified
    // Line 5: valid r2
    // Line 6: truncated final line without trailing newline -> Truncated
    let wire = format!(
        "{r1_json}\n{{not-json\n{unknown_field_json}\n{tampered_json}\n{r2_json}\n{{\"author\":\"trunc"
    );

    let loaded = load(&wire);
    assert!(!loaded.is_clean());
    assert_eq!(loaded.log.len(), 2);
    assert_eq!(loaded.skipped_count(), 4);

    assert_eq!(loaded.skipped[0].line, 2);
    assert!(matches!(loaded.skipped[0].reason, SkipReason::Malformed(_)));

    assert_eq!(loaded.skipped[1].line, 3);
    assert!(matches!(loaded.skipped[1].reason, SkipReason::Malformed(_)));

    assert_eq!(loaded.skipped[2].line, 4);
    assert!(matches!(
        loaded.skipped[2].reason,
        SkipReason::Unverified(_)
    ));

    assert_eq!(loaded.skipped[3].line, 6);
    assert_eq!(loaded.skipped[3].reason, SkipReason::Truncated);

    // A clean to_jsonl serialization reloads with zero skips and identical log.
    let canonical = to_jsonl(&loaded.log).expect("serialize clean log");
    let reloaded = load(&canonical);
    assert!(reloaded.is_clean());
    assert_eq!(reloaded.skipped_count(), 0);
    assert_eq!(reloaded.log, loaded.log);
}

#[test]
fn offline_replay_merge_is_commutative_associative_and_idempotent_under_duplicates() {
    let r1 = LogRecord::sign(&key(1), 1, account_keyed(1, "alice")).expect("r1");
    let r2 = LogRecord::sign(&key(2), 1, account_keyed(2, "bob")).expect("r2");
    let r3 = LogRecord::sign(&key(3), 2, account_keyed(3, "carol")).expect("r3");
    let r4 = LogRecord::sign(
        &key(1),
        3,
        DirectoryEntry::AccountVerified { id: pub_hex(1) },
    )
    .expect("r4");

    let mut a = Log::default();
    assert!(a.insert(r1.clone()).expect("first insert r1"));
    assert!(
        !a.insert(r1.clone())
            .expect("duplicate replay r1 is idempotent")
    );
    assert!(a.insert(r2.clone()).expect("first insert r2"));

    let mut b = Log::default();
    assert!(b.insert(r2.clone()).expect("first insert r2"));
    assert!(b.insert(r3.clone()).expect("first insert r3"));

    let mut c = Log::default();
    assert!(c.insert(r3.clone()).expect("first insert r3"));
    assert!(c.insert(r4.clone()).expect("first insert r4"));

    // Commutative, associative, and idempotent.
    assert_eq!(merge(&a, &b), merge(&b, &a));
    assert_eq!(merge(&merge(&a, &b), &c), merge(&a, &merge(&b, &c)));
    assert_eq!(merge(&a, &a), a);

    let full = merge(&merge(&a, &b), &c);
    assert_eq!(full.len(), 4);
    assert_eq!(full.highest_lamport(), 3);

    // Deterministic order: lamport ascending, then author ascending, then hash ascending.
    let keys: Vec<_> = full.records().map(LogRecord::key).collect();
    let mut sorted_keys = keys.clone();
    sorted_keys.sort();
    assert_eq!(keys, sorted_keys);
}

#[test]
fn offline_replay_apply_produces_identical_directory_and_refusals_across_permutations() {
    let valid_create = LogRecord::sign(&key(1), 1, account_keyed(1, "alice")).expect("create");
    let valid_verify = LogRecord::sign(
        &key(1),
        2,
        DirectoryEntry::AccountVerified { id: pub_hex(1) },
    )
    .expect("verify");
    // Verifying an unknown account must be refused deterministically by Directory::apply.
    let orphan_verify = LogRecord::sign(
        &key(9),
        2,
        DirectoryEntry::AccountVerified { id: pub_hex(9) },
    )
    .expect("orphan verify");

    let forward_order = [
        valid_create.clone(),
        valid_verify.clone(),
        orphan_verify.clone(),
    ];
    let reverse_order = [orphan_verify, valid_verify, valid_create];

    let mut log_fwd = Log::default();
    for rec in forward_order {
        log_fwd.insert(rec).expect("insert fwd");
    }
    let mut log_rev = Log::default();
    for rec in reverse_order {
        log_rev.insert(rec).expect("insert rev");
    }
    assert_eq!(log_fwd, log_rev);

    let mut dir_fwd = Directory::new();
    let applied_fwd = apply(&mut dir_fwd, &log_fwd);

    let mut dir_rev = Directory::new();
    let applied_rev = apply(&mut dir_rev, &log_rev);

    assert_eq!(dir_fwd, dir_rev);
    assert_eq!(applied_fwd, applied_rev);
    assert!(!applied_fwd.is_clean());
    assert_eq!(applied_fwd.applied, 2);
    assert_eq!(applied_fwd.refused_count(), 1);
    assert_eq!(applied_fwd.total_processed(), 3);
}
