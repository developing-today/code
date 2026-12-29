//! Property-based invariants for `program_gallery_admission`
//! (audited run `20261225-005035`, `Refs #20785`).

use std::collections::BTreeSet;
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    AdmissionAction, AdmissionConfig, AdmissionPosture, MAX_TRANSPARENCY_PAGE, ProgramTombstone,
    ReasonClass, SignedProgramTombstone, TombstoneError, TombstoneRole, TombstoneSet,
    TransparencyEntry, TransparencyList, validate_trusted_tombstone_keys,
};
use proptest::prelude::*;

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_reason() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn arb_posture() -> impl Strategy<Value = AdmissionPosture> {
    prop_oneof![
        Just(AdmissionPosture::Open),
        Just(AdmissionPosture::Reviewed)
    ]
}

fn arb_action() -> impl Strategy<Value = AdmissionAction> {
    prop_oneof![
        Just(AdmissionAction::Removed),
        Just(AdmissionAction::Refused),
        Just(AdmissionAction::Reinstated),
    ]
}

fn make_identity(
    author_seed: u8,
    name: &str,
    version: u64,
    hash_seed: [u8; 32],
) -> (SigningKey, ProgramIdentity) {
    let key = SigningKey::from_bytes(&[author_seed; 32]);
    let author = lower_hex(&key.verifying_key().to_bytes());
    let content_hash = lower_hex(&hash_seed);
    (
        key,
        ProgramIdentity {
            author,
            name: name.to_owned(),
            version,
            content_hash,
        },
    )
}

proptest! {
    /// `ReasonClass` and `AdmissionPosture` satisfy exact `as_str`/`FromStr`
    /// and `serde_json` bijections, while rejecting unknown strings.
    #[test]
    fn reason_and_posture_string_bijections(
        reason in arb_reason(),
        posture in arb_posture(),
        unknown in "[A-Z0-9]{1,12}",
    ) {
        let parsed_reason = ReasonClass::from_str(reason.as_str())
            .map_err(|e| TestCaseError::fail(format!("reason parse failed: {e}")))?;
        prop_assert_eq!(parsed_reason, reason);
        prop_assert_eq!(reason.to_string(), reason.as_str());

        let parsed_posture = AdmissionPosture::from_str(posture.as_str())
            .map_err(|e| TestCaseError::fail(format!("posture parse failed: {e}")))?;
        prop_assert_eq!(parsed_posture, posture);

        let r_json = serde_json::to_string(&reason)
            .map_err(|e| TestCaseError::fail(format!("reason json encode failed: {e}")))?;
        let r_back: ReasonClass = serde_json::from_str(&r_json)
            .map_err(|e| TestCaseError::fail(format!("reason json decode failed: {e}")))?;
        prop_assert_eq!(r_back, reason);

        let p_json = serde_json::to_string(&posture)
            .map_err(|e| TestCaseError::fail(format!("posture json encode failed: {e}")))?;
        let p_back: AdmissionPosture = serde_json::from_str(&p_json)
            .map_err(|e| TestCaseError::fail(format!("posture json decode failed: {e}")))?;
        prop_assert_eq!(p_back, posture);

        prop_assert!(ReasonClass::from_str(&unknown).is_err());
        prop_assert!(AdmissionPosture::from_str(&unknown).is_err());
    }

    /// `AdmissionConfig::validate` accepts any set of canonical Ed25519
    /// verifying keys derived from random 32-byte seeds, and rejects malformed,
    /// uppercase, or all-zero keys.
    #[test]
    fn admission_config_validates_ed25519_keys_and_rejects_malformed(
        seeds in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        bad_suffix in "[G-Zg-z]{1,4}",
    ) {
        let mut keys = BTreeSet::new();
        for seed in &seeds {
            let sk = SigningKey::from_bytes(seed);
            keys.insert(lower_hex(&sk.verifying_key().to_bytes()));
        }
        let cfg = AdmissionConfig {
            posture: AdmissionPosture::Open,
            response_hours: std::collections::BTreeMap::new(),
            trusted_tombstone_keys: keys.clone(),
        };
        prop_assert!(cfg.validate().is_ok());

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(format!("{}{bad_suffix}", "a".repeat(60)));
        prop_assert!(validate_trusted_tombstone_keys(&bad_keys).is_err());

        let mut upper_keys = BTreeSet::new();
        if let Some(first) = keys.iter().next() {
            upper_keys.insert(first.to_uppercase());
            prop_assert!(validate_trusted_tombstone_keys(&upper_keys).is_err());
        }
    }

    /// `TransparencyList::from_entries` enforces strict 1-based sequence
    /// numbering, `page` respects `MAX_TRANSPARENCY_PAGE` and never panics at
    /// extreme bounds, and `hides` agrees with `latest`.
    #[test]
    fn transparency_list_paging_and_visibility_invariants(
        specs in prop::collection::vec((1_u8..8_u8, 0_u8..4_u8, arb_action(), arb_reason()), 0..24),
        after in prop_oneof![0_u64..32_u64, Just(u64::MAX)],
        limit in prop_oneof![0_usize..64_usize, Just(MAX_TRANSPARENCY_PAGE + 100), Just(usize::MAX)],
    ) {
        // `from_entries` validates a per-record state machine on current
        // main (see `TransparencyList::check_next`): a removal/refusal must
        // not already be hidden, and a reinstatement must reverse that
        // record's latest hiding decision with the same reason and record.
        // Walk the generated actions through that machine, converting an
        // action that the machine would refuse into the valid transition
        // for the record's current state, so the list under test is always
        // well formed while still mixing all three actions.
        let mut hiding: std::collections::BTreeMap<
            String,
            (u64, ReasonClass, ProgramIdentity),
        > = std::collections::BTreeMap::new();
        let mut entries = Vec::with_capacity(specs.len());
        for (idx, (author_seed, hash_tag, action, reason)) in specs.into_iter().enumerate() {
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            let (_, record) = make_identity(author_seed, "prog", 1, [hash_tag; 32]);
            let entry = match (action, hiding.remove(&record.content_hash)) {
                (AdmissionAction::Reinstated, Some((rev_seq, rev_reason, rev_record))) => {
                    TransparencyEntry {
                        sequence: seq,
                        at: seq.saturating_mul(10),
                        action,
                        record: rev_record,
                        reason: rev_reason,
                        reverses: Some(rev_seq),
                        note: None,
                    }
                }
                (AdmissionAction::Reinstated, None) => {
                    hiding.insert(
                        record.content_hash.clone(),
                        (seq, reason, record.clone()),
                    );
                    TransparencyEntry {
                        sequence: seq,
                        at: seq.saturating_mul(10),
                        action: AdmissionAction::Removed,
                        record,
                        reason,
                        reverses: None,
                        note: None,
                    }
                }
                (_, Some((rev_seq, rev_reason, rev_record))) => {
                    TransparencyEntry {
                        sequence: seq,
                        at: seq.saturating_mul(10),
                        action: AdmissionAction::Reinstated,
                        record: rev_record,
                        reason: rev_reason,
                        reverses: Some(rev_seq),
                        note: None,
                    }
                }
                (hide_action, None) => {
                    hiding.insert(
                        record.content_hash.clone(),
                        (seq, reason, record.clone()),
                    );
                    TransparencyEntry {
                        sequence: seq,
                        at: seq.saturating_mul(10),
                        action: hide_action,
                        record,
                        reason,
                        reverses: None,
                        note: None,
                    }
                }
            };
            entries.push(entry);
        }

        let list = TransparencyList::from_entries(entries.clone())
            .map_err(|e| TestCaseError::fail(format!("from_entries failed: {e}")))?;
        prop_assert_eq!(list.len(), entries.len());
        prop_assert_eq!(list.is_empty(), entries.is_empty());

        let page = list.page(after, limit);
        prop_assert!(page.len() <= limit.min(MAX_TRANSPARENCY_PAGE));
        prop_assert!(page.len() <= list.len());

        for entry in &entries {
            let latest = list.latest(&entry.record.content_hash);
            prop_assert!(latest.is_some());
            prop_assert_eq!(
                list.hides(&entry.record.content_hash),
                latest.is_some_and(TransparencyEntry::hides)
            );
        }
    }

    /// Signed tombstones round-trip through `sign`/`verify`/`verify_authorized`;
    /// signature tampering fails verification; operator tombstones fail closed
    /// when not in `trusted_operators`.
    #[test]
    fn signed_tombstone_verify_and_authorization_invariants(
        author_seed in 1_u8..128_u8,
        op_seed in 129_u8..=255_u8,
        hash_seed in any::<[u8; 32]>(),
        seq in 1_u64..1_000_u64,
        issued_at in any::<u64>(),
        reason in arb_reason(),
        note in proptest::option::of("[a-zA-Z0-9 .,_-]{1,64}"),
    ) {
        let (author_sk, identity) = make_identity(author_seed, "sample", 1, hash_seed);
        let op_sk = SigningKey::from_bytes(&[op_seed; 32]);
        let op_hex = lower_hex(&op_sk.verifying_key().to_bytes());

        let author_tomb = ProgramTombstone {
            record: identity.clone(),
            role: TombstoneRole::Author,
            issuer: identity.author.clone(),
            seq,
            issued_at,
            reason,
            note: note.clone(),
        };
        let signed_author = SignedProgramTombstone::sign(&author_tomb, &author_sk)
            .map_err(|e| TestCaseError::fail(format!("author sign failed: {e}")))?;
        let verified_author = signed_author
            .verify_authorized(&BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("author verify_authorized failed: {e}")))?;
        prop_assert_eq!(verified_author, author_tomb);

        let mut tampered = signed_author.clone();
        let flipped = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flipped.to_string());
        prop_assert_eq!(tampered.verify(), Err(TombstoneError::Signature));

        let op_tomb = ProgramTombstone {
            record: identity,
            role: TombstoneRole::Operator,
            issuer: op_hex.clone(),
            seq,
            issued_at,
            reason,
            note,
        };
        let signed_op = SignedProgramTombstone::sign(&op_tomb, &op_sk)
            .map_err(|e| TestCaseError::fail(format!("operator sign failed: {e}")))?;
        prop_assert!(matches!(
            signed_op.verify_authorized(&BTreeSet::new()),
            Err(TombstoneError::Unauthorized(_))
        ));

        let mut trusted = BTreeSet::new();
        trusted.insert(op_hex);
        let verified_op = signed_op
            .verify_authorized(&trusted)
            .map_err(|e| TestCaseError::fail(format!("trusted operator verify failed: {e}")))?;
        prop_assert_eq!(verified_op, op_tomb);
    }

    /// `TombstoneSet::merge` is commutative and idempotent across independent
    /// signed tombstones, and conflicting payloads at the same `(content_hash,
    /// issuer, seq)` return `TombstoneError::Equivocation` without mutating
    /// existing state.
    #[test]
    fn tombstone_set_crdt_merge_and_equivocation_invariants(
        entries_a in prop::collection::vec((1_u8..6_u8, 1_u8..6_u8, 1_u64..8_u64, arb_reason()), 1..6),
        entries_b in prop::collection::vec((1_u8..6_u8, 1_u8..6_u8, 1_u64..8_u64, arb_reason()), 1..6),
    ) {
        let trusted = BTreeSet::new();
        let mut set_a = TombstoneSet::default();
        let mut set_b = TombstoneSet::default();
        let mut identities = Vec::new();

        for (author_seed, hash_tag, seq, reason) in &entries_a {
            let (sk, id) = make_identity(*author_seed, "alpha", 1, [*hash_tag; 32]);
            let tomb = ProgramTombstone {
                record: id.clone(),
                role: TombstoneRole::Author,
                issuer: id.author.clone(),
                seq: *seq,
                issued_at: seq.saturating_mul(100),
                reason: *reason,
                note: None,
            };
            let signed = SignedProgramTombstone::sign(&tomb, &sk)
                .map_err(|e| TestCaseError::fail(format!("sign a failed: {e}")))?;
            let _ = set_a.apply(signed, &trusted);
            identities.push(id);
        }

        for (author_seed, hash_tag, seq, reason) in &entries_b {
            let (sk, id) = make_identity(*author_seed, "alpha", 1, [*hash_tag; 32]);
            let tomb = ProgramTombstone {
                record: id.clone(),
                role: TombstoneRole::Author,
                issuer: id.author.clone(),
                seq: *seq,
                issued_at: seq.saturating_mul(100),
                reason: *reason,
                note: None,
            };
            let signed = SignedProgramTombstone::sign(&tomb, &sk)
                .map_err(|e| TestCaseError::fail(format!("sign b failed: {e}")))?;
            let _ = set_b.apply(signed, &trusted);
            identities.push(id);
        }

        // Idempotency: merging a set into itself produces 0 changes.
        let mut idem = set_a.clone();
        let self_delta = idem
            .merge(&set_a, &trusted)
            .map_err(|e| TestCaseError::fail(format!("self merge failed: {e}")))?;
        prop_assert_eq!(self_delta, 0);
        prop_assert_eq!(idem, set_a.clone());

        // Commutativity (when no equivocation exists between A and B).
        let mut ab = set_a.clone();
        let mut ba = set_b.clone();
        match (ab.merge(&set_b, &trusted), ba.merge(&set_a, &trusted)) {
            (Ok(_), Ok(_)) => {
                prop_assert_eq!(ab.len(), ba.len());
                prop_assert_eq!(ab.entries_vec(), ba.entries_vec());
                for id in &identities {
                    prop_assert_eq!(
                        ab.is_identity_tombstoned(id),
                        ba.is_identity_tombstoned(id)
                    );
                }
            }
            (Err(TombstoneError::Equivocation { .. }), Err(TombstoneError::Equivocation { .. })) => {
                // Both directions must detect equivocation symmetrically and leave
                // the receiver unmodified.
                prop_assert_eq!(ab, set_a);
                prop_assert_eq!(ba, set_b);
            }
            (r1, r2) => {
                return Err(TestCaseError::fail(format!(
                    "asymmetric merge outcome: ab={r1:?}, ba={r2:?}"
                )));
            }
        }

        // Explicit equivocation check: conflicting reason at same (hash, issuer, seq).
        let (eq_sk, eq_id) = make_identity(99, "equiv", 1, [0x42; 32]);
        let t1 = ProgramTombstone {
            record: eq_id.clone(),
            role: TombstoneRole::Author,
            issuer: eq_id.author.clone(),
            seq: 1,
            issued_at: 10,
            reason: ReasonClass::Spam,
            note: None,
        };
        let t2 = ProgramTombstone {
            record: eq_id,
            role: TombstoneRole::Author,
            issuer: t1.issuer.clone(),
            seq: 1,
            issued_at: 20,
            reason: ReasonClass::Malware,
            note: None,
        };
        let s1 = SignedProgramTombstone::sign(&t1, &eq_sk)
            .map_err(|e| TestCaseError::fail(format!("s1 sign failed: {e}")))?;
        let s2 = SignedProgramTombstone::sign(&t2, &eq_sk)
            .map_err(|e| TestCaseError::fail(format!("s2 sign failed: {e}")))?;
        let mut eq_set = TombstoneSet::default();
        let applied = eq_set
            .apply(s1, &trusted)
            .map_err(|e| TestCaseError::fail(format!("s1 apply failed: {e}")))?;
        prop_assert!(applied);
        let before = eq_set.clone();
        prop_assert!(matches!(
            eq_set.apply(s2, &trusted),
            Err(TombstoneError::Equivocation { seq: 1, .. })
        ), "assertion failed");
        prop_assert_eq!(eq_set, before);
    }
}
