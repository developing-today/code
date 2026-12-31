#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::replay`
//! (`Replica`, `Progress`, `check_id`, and `ReplayGraph` trust/pin invariants, Refs #4406).

use std::fmt::Write as _;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, ReplayGraph, Replica, Trust,
    check_id,
};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sign_public_replay(seed: u8, payload: &[u8]) -> (String, String) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let issuer = hex_lower(&key.verifying_key().to_bytes());
    let body = format!(
        r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"{issuer}","payload":"{}"}}"#,
        STANDARD.encode(payload)
    );
    let sig = hex_lower(&key.sign(body.as_bytes()).to_bytes());
    let trimmed = body.trim_end_matches('}');
    (issuer, format!(r#"{trimmed},"signature":"{sig}"}}"#))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn progress_pinned_saturates_and_is_complete_matches_next(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        next in prop::option::of("[0-9a-f]{64}"),
    ) {
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);

        let Ok(json) = serde_json::to_value(&progress) else {
            prop_assert!(false, "Progress must serialize to JSON");
            return Ok(());
        };
        prop_assert_eq!(json.get("copied").and_then(serde_json::Value::as_u64), u64::try_from(copied).ok());
        prop_assert_eq!(json.get("quarantined").and_then(serde_json::Value::as_u64), u64::try_from(quarantined).ok());
    }

    #[test]
    fn check_id_accepts_only_64_lowercase_hex_chars(
        digest in any::<[u8; 32]>(),
        short_len in 0usize..64,
        extra_len in 1usize..16,
        bad_pos in 0usize..64,
        bad_char in prop::sample::select(vec!['g', 'z', 'G', ' ', '-', '_', '!']),
    ) {
        let valid = hex_lower(&digest);
        prop_assert!(check_id(&valid).is_ok());

        // Uppercase hex must be rejected if any alpha hex digit is present.
        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(check_id(&upper).is_err());
        }

        // Shorter and longer strings must be rejected.
        prop_assert!(check_id(&valid[..short_len]).is_err());
        let too_long = format!("{valid}{}", "0".repeat(extra_len));
        prop_assert!(check_id(&too_long).is_err());

        // Any non-hex character in a 64-char string must be rejected.
        let mut mutated: Vec<char> = valid.chars().collect();
        if let Some(slot) = mutated.get_mut(bad_pos) {
            *slot = bad_char;
        }
        let invalid_str: String = mutated.into_iter().collect();
        prop_assert!(check_id(&invalid_str).is_err());
    }

    #[test]
    fn replica_open_with_slots_clamps_minimum_and_tracks_writers(
        slots in 0usize..=64,
        writer_seeds in prop::collection::vec(1u8..=200, 0..6),
        probe_seed in 201u8..=250,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|&s| SecretKey::from_bytes(&[s; 32]).public())
            .collect();
        let probe = SecretKey::from_bytes(&[probe_seed; 32]).public();

        let Ok(replica) = Replica::open_with_slots(dir.path(), &[], &writers, slots) else {
            prop_assert!(false, "Replica::open_with_slots failed");
            return Ok(());
        };
        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }
        prop_assert!(!replica.is_writer(&probe));

        let Ok(default_dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create second tempdir");
            return Ok(());
        };
        let Ok(default_replica) = Replica::open(default_dir.path(), &[], &writers) else {
            prop_assert!(false, "Replica::open failed");
            return Ok(());
        };
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
    }

    #[test]
    fn replay_graph_pin_verification_and_rotation_visibility(
        seed in 1u8..=250,
        payload in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let (issuer, wire) = sign_public_replay(seed, &payload);
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };

        {
            let Ok(graph) = ReplayGraph::open(dir.path(), std::slice::from_ref(&issuer)) else {
                prop_assert!(false, "ReplayGraph::open failed");
                return Ok(());
            };
            let Ok(ev) = graph.put(wire.as_bytes(), None) else {
                prop_assert!(false, "ReplayGraph::put failed for valid signed envelope");
                return Ok(());
            };
            prop_assert_eq!(ev.trust, Trust::Pinned);
            prop_assert!(check_id(&ev.id).is_ok());
            prop_assert_eq!(graph.contains(&ev.id).ok(), Some(true));

            // Exact expected-id put is idempotent; mismatched expected-id is rejected.
            prop_assert!(graph.put(wire.as_bytes(), Some(&ev.id)).is_ok());
            let wrong_id = if ev.id.starts_with('0') {
                format!("1{}", &ev.id[1..])
            } else {
                format!("0{}", &ev.id[1..])
            };
            prop_assert!(graph.put(wire.as_bytes(), Some(&wrong_id)).is_err());

            // Trusted get returns exact original bytes; page lists the id.
            let Ok((meta, bytes)) = graph.get(&ev.id, false) else {
                prop_assert!(false, "pinned envelope must be readable with include_untrusted=false");
                return Ok(());
            };
            prop_assert_eq!(meta.trust, Trust::Pinned);
            prop_assert_eq!(bytes, wire.as_bytes());
            let Ok(page) = graph.page(None, false) else {
                prop_assert!(false, "page failed");
                return Ok(());
            };
            prop_assert_eq!(page, vec![ev.id.clone()]);
        }

        // Re-opening without pins hides the envelope from trusted reads but preserves untrusted access.
        let Ok(unpinned_graph) = ReplayGraph::open(dir.path(), &[]) else {
            prop_assert!(false, "re-open without pins failed");
            return Ok(());
        };
        let Ok(trusted_page) = unpinned_graph.page(None, false) else {
            prop_assert!(false, "trusted page failed");
            return Ok(());
        };
        prop_assert!(trusted_page.is_empty());

        let Ok(all_page) = unpinned_graph.page(None, true) else {
            prop_assert!(false, "untrusted page failed");
            return Ok(());
        };
        prop_assert_eq!(all_page.len(), 1);
        if let Some(id) = all_page.first() {
            prop_assert!(unpinned_graph.get(id, false).is_err());
            let Ok((meta, bytes)) = unpinned_graph.get(id, true) else {
                prop_assert!(false, "untrusted get must succeed");
                return Ok(());
            };
            prop_assert_eq!(meta.trust, Trust::Unpinned);
            prop_assert_eq!(bytes, wire.as_bytes());
        }
    }

    #[test]
    fn replay_graph_rejects_oversized_and_private_namespace(
        seed in 1u8..=250,
        extra in 1usize..=64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let (issuer, wire) = sign_public_replay(seed, b"sample");
        let Ok(graph) = ReplayGraph::open(dir.path(), &[issuer]) else {
            prop_assert!(false, "ReplayGraph::open failed");
            return Ok(());
        };

        let oversized = vec![b'x'; MAX_BYTES + extra];
        prop_assert!(graph.put(&oversized, None).is_err());

        let private_wire = wire.replace("public/replays", "private/replays");
        prop_assert!(graph.put(private_wire.as_bytes(), None).is_err());
    }
}

#[test]
fn replay_protocol_constants_are_well_formed() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert!(DEFAULT_MAX_CONCURRENT_SLOTS >= 1);
    assert!(PAGE >= 1);
    assert!(MAX_BYTES >= 1024);
}
