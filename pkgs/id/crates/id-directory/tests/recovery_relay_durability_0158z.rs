//! Durability, restart persistence, and replay-hardening tests for
//! `id_directory::recovery_relay` (#2382, #4409, #25105).

use anyhow::{Result, ensure};
use ed25519_dalek::SigningKey;
use id_directory::recovery::{AnnexEntry, AnnexRecord};
use id_directory::recovery_relay::{RecoveryRelay, Relay, Relayed, RelayedRecord};
use tempfile::tempdir;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn signed_request(seed: u8, identity_char: char, created_at: u64, reason: &str) -> Result<AnnexRecord> {
    let admin = SigningKey::from_bytes(&[seed; 32]);
    let device = SigningKey::from_bytes(&[seed.wrapping_add(1); 32]);
    let identity = std::iter::repeat_n(identity_char, 64).collect::<String>();
    let head = std::iter::repeat_n('f', 64).collect::<String>();
    AnnexRecord::sign(
        &admin,
        head.clone(),
        AnnexEntry::RecoveryRequest {
            identity_id: identity,
            keyset_head_hash: head,
            successor_admin_key: hex_key(&admin),
            successor_device_key: hex_key(&device),
            created_at,
            reason: reason.to_owned(),
        },
    )
}

#[test]
fn relay_clamps_first_seen_to_created_at_and_deduplicates_immutably() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("recovery-relay.jsonl");
    let mut relay = RecoveryRelay::open(&path)?;

    let req = signed_request(41, 'a', 1_000, "lost device")?;
    let hash = req.hash.clone();

    // Passing now < created_at must clamp first_seen to created_at.
    let first = relay.relay(RelayedRecord::Annex(req.clone()), 900)?;
    assert_eq!(
        first,
        Relay {
            first_seen: 1_000,
            new: true,
        }
    );

    // Re-relaying the same record at a later timestamp must not move first_seen.
    let second = relay.relay(RelayedRecord::Annex(req), 2_500)?;
    assert_eq!(
        second,
        Relay {
            first_seen: 1_000,
            new: false,
        }
    );
    assert_eq!(relay.first_seen(&hash), Some(1_000));
    Ok(())
}

#[test]
fn relay_persists_multiple_identities_across_restart_and_skips_exact_duplicates() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("recovery-multi.jsonl");

    let req_a = signed_request(51, 'a', 1_000, "identity-a request")?;
    let req_b = signed_request(53, 'b', 1_200, "identity-b request")?;
    let id_a = "a".repeat(64);
    let id_b = "b".repeat(64);
    let hash_a = req_a.hash.clone();
    let hash_b = req_b.hash.clone();

    {
        let mut relay = RecoveryRelay::open(&path)?;
        let r1 = relay.relay(RelayedRecord::Annex(req_a.clone()), 1_050)?;
        let r2 = relay.relay(RelayedRecord::Annex(req_b), 1_250)?;
        assert!(r1.new && r2.new);
    }

    // Append an identical duplicate line to simulate crash-replay duplication.
    let dup = Relayed {
        first_seen: 1_050,
        record: RelayedRecord::Annex(req_a),
    };
    let mut existing = std::fs::read_to_string(&path)?;
    existing.push_str(&serde_json::to_string(&dup)?);
    existing.push('\n');
    std::fs::write(&path, existing)?;

    let reopened = RecoveryRelay::open(&path)?;
    assert_eq!(reopened.first_seen(&hash_a), Some(1_050));
    assert_eq!(reopened.first_seen(&hash_b), Some(1_250));
    assert!(reopened.annex_record(&hash_a).is_some());
    assert!(reopened.annex_record(&hash_b).is_some());
    assert_eq!(reopened.annex(&id_a).len(), 1);
    assert_eq!(reopened.annex(&id_b).len(), 1);
    assert_eq!(reopened.annex(&id_a)[0].first_seen, 1_050);
    assert_eq!(reopened.annex(&id_b)[0].first_seen, 1_250);
    Ok(())
}

#[test]
fn open_rejects_tampered_signature_and_conflicting_duplicate_lines() -> Result<()> {
    let dir = tempdir()?;

    // 1. Tampered signature must be rejected on open.
    let bad_sig_path = dir.path().join("bad-sig.jsonl");
    let mut tampered = signed_request(61, 'c', 1_000, "tamper check")?;
    tampered.signature = "00".repeat(64);
    let bad_entry = Relayed {
        first_seen: 1_000,
        record: RelayedRecord::Annex(tampered),
    };
    std::fs::write(
        &bad_sig_path,
        format!("{}\n", serde_json::to_string(&bad_entry)?),
    )?;
    ensure!(
        RecoveryRelay::open(&bad_sig_path).is_err(),
        "open must reject a persisted record whose signature does not verify"
    );

    // 2. Conflicting first_seen for the same hash must be rejected on open.
    let conflict_path = dir.path().join("conflict.jsonl");
    let valid = signed_request(63, 'd', 1_000, "conflict check")?;
    let line1 = serde_json::to_string(&Relayed {
        first_seen: 1_100,
        record: RelayedRecord::Annex(valid.clone()),
    })?;
    let line2 = serde_json::to_string(&Relayed {
        first_seen: 1_050,
        record: RelayedRecord::Annex(valid),
    })?;
    std::fs::write(&conflict_path, format!("{line1}\n{line2}\n"))?;
    ensure!(
        RecoveryRelay::open(&conflict_path).is_err(),
        "open must reject conflicting duplicate first_seen timestamps"
    );

    Ok(())
}
