//! Defensive offline-replay and trust-quarantine adversarial tests for
//! `id_store::replay_graph` (Refs #28956).
//!
//! Covers strict lowercase-hex ID/pin validation, canonical JSON / duplicate-key
//! / unknown-field / schema enforcement, `Trust` classification and quarantine
//! isolation, dynamic local trust re-projection across pin rotations on reopen,
//! and predecessor-edge plus exclusive-cursor pagination invariants.

use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use id_store::replay_graph::{ReplayGraph, Trust, check_id};
use serde::Serialize;
use tempfile::tempdir;

#[derive(Serialize)]
struct SignedBody<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: &'a Option<String>,
    issuer: &'a str,
    payload: &'a str,
}

#[derive(Serialize)]
struct WireEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_hex(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_bytes())
}

fn signed_envelope_bytes(
    key: &SigningKey,
    kind: &str,
    previous: Option<String>,
    raw_payload: &[u8],
    corrupt_sig: bool,
) -> Result<Vec<u8>> {
    let issuer = key_hex(key);
    let payload = STANDARD.encode(raw_payload);
    let body = SignedBody {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: &issuer,
        payload: &payload,
    };
    let mut sig_bytes = key.sign(&serde_json::to_vec(&body)?).to_bytes();
    if corrupt_sig {
        sig_bytes[0] ^= 0x01;
    }
    let env = WireEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: Some(issuer),
        payload,
        signature: Some(hex::encode(sig_bytes)),
    };
    Ok(serde_json::to_vec(&env)?)
}

fn unsigned_envelope_bytes(kind: &str, raw_payload: &[u8]) -> Result<Vec<u8>> {
    let env = WireEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: None,
        issuer: None,
        payload: STANDARD.encode(raw_payload),
        signature: None,
    };
    Ok(serde_json::to_vec(&env)?)
}

#[test]
fn check_id_and_open_reject_uppercase_truncated_or_malformed_hex() -> Result<()> {
    let valid_lower = "a".repeat(64);
    let upper = "A".repeat(64);
    let short = "a".repeat(62);
    let non_hex = format!("{}zz", "a".repeat(62));

    assert!(check_id(&valid_lower).is_ok());
    assert!(check_id(&upper).is_err());
    assert!(check_id(&short).is_err());
    assert!(check_id(&non_hex).is_err());

    let dir = tempdir()?;
    let k = make_key(0x11);
    let upper_pin = key_hex(&k).to_ascii_uppercase();
    assert!(ReplayGraph::open(dir.path(), &[upper_pin]).is_err());
    assert!(ReplayGraph::open(dir.path(), &["not-a-valid-pin".to_owned()]).is_err());
    Ok(())
}

#[test]
fn canonical_json_duplicate_keys_unknown_fields_and_expected_id_mismatch_are_refused() -> Result<()>
{
    let dir = tempdir()?;
    let k = make_key(0x21);
    let graph = ReplayGraph::open(dir.path(), &[key_hex(&k)])?;

    // 1. Non-canonical JSON (extra whitespace) is refused.
    let valid_bytes = unsigned_envelope_bytes("run", b"payload-1")?;
    let mut padded = Vec::with_capacity(valid_bytes.len() + 1);
    padded.extend_from_slice(&valid_bytes);
    padded.push(b' ');
    assert!(graph.put(&padded, None).is_err());

    // 2. Duplicate JSON keys are refused.
    let dup_json = br#"{"schema":"id.replay.public/v1","schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"YQ==","signature":null}"#;
    assert!(graph.put(dup_json, None).is_err());

    // 3. Unknown JSON fields are refused (deny_unknown_fields).
    let unknown_field = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"YQ==","signature":null,"extra":1}"#;
    assert!(graph.put(unknown_field, None).is_err());

    // 4. Wrong schema, wrong namespace, or unsupported kind are refused.
    let wrong_schema = br#"{"schema":"id.replay.public/v2","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"YQ==","signature":null}"#;
    let wrong_ns = br#"{"schema":"id.replay.public/v1","namespace":"private/replays","kind":"run","previous":null,"issuer":null,"payload":"YQ==","signature":null}"#;
    let wrong_kind = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"evil","previous":null,"issuer":null,"payload":"YQ==","signature":null}"#;
    assert!(graph.put(wrong_schema, None).is_err());
    assert!(graph.put(wrong_ns, None).is_err());
    assert!(graph.put(wrong_kind, None).is_err());

    // 5. Invalid base64 payload is refused.
    let bad_b64 = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"!!!not-base64!!!","signature":null}"#;
    assert!(graph.put(bad_b64, None).is_err());

    // 6. Mismatched expected content ID is refused without persisting.
    let wrong_expected = "0".repeat(64);
    assert!(graph.put(&valid_bytes, Some(&wrong_expected)).is_err());

    assert!(graph.page(None, true)?.is_empty());
    Ok(())
}

#[test]
fn trust_classification_quarantine_isolation_and_idempotent_put() -> Result<()> {
    let dir = tempdir()?;
    let pinned_key = make_key(0x31);
    let unpinned_key = make_key(0x32);
    let graph = ReplayGraph::open(dir.path(), &[key_hex(&pinned_key)])?;

    let pinned_bytes = signed_envelope_bytes(&pinned_key, "run", None, b"pinned-data", false)?;
    let unpinned_bytes =
        signed_envelope_bytes(&unpinned_key, "receipt", None, b"unpinned-data", false)?;
    let unsigned_bytes = unsigned_envelope_bytes("artifact", b"unsigned-data")?;
    let invalid_bytes =
        signed_envelope_bytes(&pinned_key, "encrypted", None, b"tampered-data", true)?;

    let e_pinned = graph.put(&pinned_bytes, None)?;
    let e_unpinned = graph.put(&unpinned_bytes, None)?;
    let e_unsigned = graph.put(&unsigned_bytes, None)?;
    let e_invalid = graph.put(&invalid_bytes, None)?;

    assert_eq!(e_pinned.trust, Trust::Pinned);
    assert_eq!(e_unpinned.trust, Trust::Unpinned);
    assert_eq!(e_unsigned.trust, Trust::Unsigned);
    assert_eq!(e_invalid.trust, Trust::Invalid);

    // Duplicate put with exact expected ID is idempotent.
    let e_pinned_dup = graph.put(&pinned_bytes, Some(&e_pinned.id))?;
    assert_eq!(e_pinned_dup.id, e_pinned.id);
    assert_eq!(e_pinned_dup.trust, Trust::Pinned);

    // Default visibility (`include_untrusted = false`) exposes ONLY Pinned.
    assert_eq!(graph.page(None, false)?, vec![e_pinned.id.clone()]);
    assert_eq!(graph.page(None, true)?.len(), 4);

    let (got_ev, got_bytes) = graph.get(&e_pinned.id, false)?;
    assert_eq!(got_ev.trust, Trust::Pinned);
    assert_eq!(got_bytes, pinned_bytes);

    for quarantined_id in [&e_unpinned.id, &e_unsigned.id, &e_invalid.id] {
        assert!(graph.contains(quarantined_id)?);
        assert!(graph.get(quarantined_id, false).is_err());
        assert!(graph.predecessor(quarantined_id).is_err());
        assert!(graph.get(quarantined_id, true).is_ok());
    }
    Ok(())
}

#[test]
fn reopen_with_rotated_pins_reprojects_local_trust_from_canonical_bytes() -> Result<()> {
    let dir = tempdir()?;
    let key_a = make_key(0x41);
    let pin_a = key_hex(&key_a);
    let bytes = signed_envelope_bytes(&key_a, "run", None, b"reproject-me", false)?;

    let stored_id = {
        let graph = ReplayGraph::open(dir.path(), std::slice::from_ref(&pin_a))?;
        let ev = graph.put(&bytes, None)?;
        assert_eq!(ev.trust, Trust::Pinned);
        ev.id
    };

    // Reopening with an empty pin set downgrades the stored record to Unpinned.
    {
        let graph = ReplayGraph::open(dir.path(), &[])?;
        assert!(graph.page(None, false)?.is_empty());
        assert!(graph.get(&stored_id, false).is_err());
        let (ev, raw) = graph.get(&stored_id, true)?;
        assert_eq!(ev.trust, Trust::Unpinned);
        assert_eq!(raw, bytes);
    }

    // Reopening with pin_a restores Trust::Pinned from the same canonical bytes.
    {
        let graph = ReplayGraph::open(dir.path(), &[pin_a])?;
        assert_eq!(graph.page(None, false)?, vec![stored_id.clone()]);
        let (ev, _) = graph.get(&stored_id, false)?;
        assert_eq!(ev.trust, Trust::Pinned);
    }
    Ok(())
}

#[test]
fn predecessor_edge_persistence_and_exclusive_cursor_pagination() -> Result<()> {
    let dir = tempdir()?;
    let key = make_key(0x51);
    let graph = ReplayGraph::open(dir.path(), &[key_hex(&key)])?;

    let root_bytes = signed_envelope_bytes(&key, "run", None, b"root-step", false)?;
    let root_ev = graph.put(&root_bytes, None)?;

    let child_bytes = signed_envelope_bytes(
        &key,
        "receipt",
        Some(root_ev.id.clone()),
        b"child-step",
        false,
    )?;
    let child_ev = graph.put(&child_bytes, None)?;

    assert!(graph.predecessor(&root_ev.id)?.is_none());
    let edge = graph.predecessor(&child_ev.id)?;
    assert!(edge.is_some());

    // Exclusive lexicographic pagination strictly advances past the cursor.
    let all = graph.page(None, false)?;
    assert_eq!(all.len(), 2);
    assert!(all[0] < all[1]);

    let after_first = graph.page(Some(&all[0]), false)?;
    assert_eq!(after_first, vec![all[1].clone()]);
    assert!(graph.page(Some(&all[1]), false)?.is_empty());

    // Malformed cursor is rejected.
    assert!(graph.page(Some("UPPERCASE_INVALID"), false).is_err());
    Ok(())
}
