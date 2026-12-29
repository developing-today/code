//! Property-based tests for `id_worlds::world` replication framing, cursors,
//! signatures, and tracker admission (`src/world/replication.rs`, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    JOURNAL_VERSION, MAX_JOURNAL_VERSION, MAX_REPLICATION_PAYLOAD_BYTES,
    REPLICATION_ENVELOPE_VERSION, REPLICATION_FRAME_MAGIC, ReplicationCursor, ReplicationEnvelope,
    ReplicationError, ReplicationKind, ReplicationTracker, SESSION_NONCE_BYTES,
    SignedReplicationEnvelope, advance_cursor, chain_base_cursor, chain_payload, frame_digest,
    payload_digest, split_entry_payload,
};
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}".prop_map(String::from)
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_nonce() -> impl Strategy<Value = [u8; SESSION_NONCE_BYTES]> {
    prop::array::uniform16(any::<u8>())
}

fn arb_kind() -> impl Strategy<Value = ReplicationKind> {
    prop_oneof![
        Just(ReplicationKind::Snapshot),
        Just(ReplicationKind::Tail),
        Just(ReplicationKind::Directory),
        Just(ReplicationKind::Module),
        Just(ReplicationKind::Terminal),
    ]
}

fn arb_line_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop::num::u8::ANY.prop_filter("non-newline", |&b| b != b'\n'),
        1..=64,
    )
    .prop_map(|mut line| {
        line.push(b'\n');
        line
    })
}

proptest! {
    #[test]
    fn chain_base_cursor_is_deterministic_and_domain_separated(
        world_id in arb_world_id(),
        source in arb_bytes32(),
        header_version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
        flip_idx in 0usize..32usize,
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        let base_again = chain_base_cursor(&world_id, &source, header_version);

        prop_assert!(base.is_base());
        prop_assert_eq!(base.ordinal, 0);
        prop_assert_eq!(base, base_again);

        let mut alt_world = world_id.clone();
        alt_world.push('x');
        let by_world = chain_base_cursor(&alt_world, &source, header_version);
        prop_assert_ne!(base.digest, by_world.digest);

        let mut alt_source = source;
        alt_source[flip_idx] ^= 0x01;
        let by_source = chain_base_cursor(&world_id, &alt_source, header_version);
        prop_assert_ne!(base.digest, by_source.digest);

        let by_version = chain_base_cursor(&world_id, &source, header_version.wrapping_add(1));
        prop_assert_ne!(base.digest, by_version.digest);
    }

    #[test]
    fn advance_cursor_increments_ordinal_and_commits_to_entry_boundaries(
        world_id in arb_world_id(),
        source in arb_bytes32(),
        header_version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
        first in prop::collection::vec(any::<u8>(), 1..=64),
        second in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        let step1 = advance_cursor(base, &first);
        let step2 = advance_cursor(step1, &second);

        prop_assert!(!step1.is_base());
        prop_assert!(!step2.is_base());
        prop_assert_eq!(step1.ordinal, 1);
        prop_assert_eq!(step2.ordinal, 2);
        prop_assert_eq!(step2.entries_ahead_of(&base), Some(2));
        prop_assert_eq!(step2.entries_ahead_of(&step1), Some(1));
        prop_assert_eq!(step1.entries_ahead_of(&step2), None);
        prop_assert_eq!(base.entries_ahead_of(&step2), None);

        let mut combined = Vec::with_capacity(first.len() + second.len());
        combined.extend_from_slice(&first);
        combined.extend_from_slice(&second);
        let single_step = advance_cursor(base, &combined);
        prop_assert_eq!(single_step.ordinal, 1);
        prop_assert_ne!(single_step.digest, step2.digest);
    }

    #[test]
    fn split_entry_payload_roundtrips_lines_and_rejects_unterminated(
        lines in prop::collection::vec(arb_line_bytes(), 0..=16),
        trailing in prop::collection::vec(
            prop::num::u8::ANY.prop_filter("non-newline", |&b| b != b'\n'),
            1..=32,
        ),
    ) {
        let mut payload = Vec::new();
        for line in &lines {
            payload.extend_from_slice(line);
        }

        let chunks = match split_entry_payload(&payload) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected split error: {err}"))),
        };

        if payload.is_empty() {
            prop_assert!(chunks.is_empty());
        } else {
            let mut reassembled = Vec::with_capacity(payload.len());
            for chunk in &chunks {
                prop_assert!(!chunk.is_empty());
                prop_assert!(chunk.ends_with(b"\n"));
                prop_assert!(chunk.len() <= MAX_REPLICATION_PAYLOAD_BYTES);
                reassembled.extend_from_slice(chunk);
            }
            prop_assert_eq!(reassembled, payload.clone());
        }

        let mut unterminated = payload;
        unterminated.extend_from_slice(&trailing);
        prop_assert_eq!(
            split_entry_payload(&unterminated),
            Err(ReplicationError::MalformedPayload)
        );
    }

    #[test]
    fn replication_kind_predicates_partition_all_variants(kind in arb_kind()) {
        let count = usize::from(kind.carries_journal_entries())
            + usize::from(kind.is_sidecar_chunk())
            + usize::from(kind.is_terminal());
        prop_assert_eq!(count, 1);
    }

    #[test]
    fn signed_frame_encode_decode_roundtrip_and_tamper_detection(
        world_id in arb_world_id(),
        secret in arb_bytes32(),
        other_secret in arb_bytes32(),
        nonce in arb_nonce(),
        prev_digest in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        prop_assume!(secret != other_secret);
        let key = SigningKey::from_bytes(&secret);
        let wrong_key = SigningKey::from_bytes(&other_secret);
        let source = *key.verifying_key().as_bytes();
        let base = chain_base_cursor(&world_id, &source, JOURNAL_VERSION);

        let env = ReplicationEnvelope::module(
            &world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            base,
            prev_digest,
            payload.clone(),
        );
        prop_assert_eq!(env.entry_count(), 0);
        prop_assert_eq!(env.payload_digest, payload_digest(&payload));

        prop_assert!(SignedReplicationEnvelope::sign(env.clone(), &wrong_key).is_none());

        let Some(signed) = SignedReplicationEnvelope::sign(env, &key) else {
            return Err(TestCaseError::fail("expected valid module envelope to sign".to_owned()));
        };
        prop_assert!(signed.verify_signature().is_ok());

        let encoded = match signed.encode_frame() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode_frame failed: {err}"))),
        };
        prop_assert!(encoded.starts_with(REPLICATION_FRAME_MAGIC));
        prop_assert_eq!(frame_digest(&encoded), frame_digest(&encoded));

        let Some(decoded) = SignedReplicationEnvelope::decode_frame(&encoded) else {
            return Err(TestCaseError::fail("decode_frame failed on valid encoded frame".to_owned()));
        };
        prop_assert_eq!(decoded, signed.clone());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(SignedReplicationEnvelope::decode_frame(&with_trailing).is_none());

        let mut tampered = signed;
        if let Some(first_sig_byte) = tampered.signature.first_mut() {
            *first_sig_byte ^= 0xFF;
        }
        prop_assert_eq!(tampered.verify_signature(), Err(ReplicationError::BadSignature));
    }

    #[test]
    fn tracker_accepts_sidecar_and_terminal_chain_and_preserves_state_on_refusal(
        world_id in arb_world_id(),
        secret in arb_bytes32(),
        nonce in arb_nonce(),
        header_version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
        dir_payload in prop::collection::vec(any::<u8>(), 0..=128),
        mod_payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let source = *key.verifying_key().as_bytes();
        let base = chain_base_cursor(&world_id, &source, header_version);

        prop_assert_eq!(
            ReplicationTracker::new(&world_id, source, 0, nonce).err(),
            Some(ReplicationError::UnsupportedJournalVersion(0))
        );
        prop_assert_eq!(
            ReplicationTracker::new(&world_id, source, MAX_JOURNAL_VERSION + 1, nonce).err(),
            Some(ReplicationError::UnsupportedJournalVersion(MAX_JOURNAL_VERSION + 1))
        );

        let mut tracker = match ReplicationTracker::new(&world_id, source, header_version, nonce) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("tracker init failed: {err}"))),
        };
        prop_assert_eq!(tracker.cursor(), base);
        prop_assert_eq!(tracker.header_version(), header_version);

        // Wrong nonce frame must be refused without mutating tracker state.
        let mut wrong_nonce = nonce;
        wrong_nonce[0] ^= 0x01;
        let bad_nonce_env = ReplicationEnvelope::directory(
            &world_id,
            source,
            header_version,
            wrong_nonce,
            base,
            [0u8; 32],
            dir_payload.clone(),
        );
        let Some(bad_nonce_signed) = SignedReplicationEnvelope::sign(bad_nonce_env, &key) else {
            return Err(TestCaseError::fail("expected bad-nonce envelope to sign".to_owned()));
        };
        let bad_nonce_bytes = match bad_nonce_signed.encode_frame() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode_frame failed: {err}"))),
        };
        prop_assert_eq!(
            tracker.accept(&bad_nonce_bytes),
            Err(ReplicationError::NonceMismatch)
        );
        prop_assert_eq!(tracker.cursor(), base);

        // Valid Directory -> Module -> Terminal frame chain.
        let dir_env = ReplicationEnvelope::directory(
            &world_id,
            source,
            header_version,
            nonce,
            base,
            [0u8; 32],
            dir_payload.clone(),
        );
        let Some(dir_signed) = SignedReplicationEnvelope::sign(dir_env, &key) else {
            return Err(TestCaseError::fail("expected directory envelope to sign".to_owned()));
        };
        let dir_bytes = match dir_signed.encode_frame() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode_frame failed: {err}"))),
        };
        let accepted_dir = match tracker.accept(&dir_bytes) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("directory accept failed: {err}"))),
        };
        prop_assert_eq!(accepted_dir.kind, ReplicationKind::Directory);
        prop_assert_eq!(accepted_dir.cursor_after, base);
        prop_assert_eq!(accepted_dir.payload, dir_payload);

        let dir_digest = frame_digest(&dir_bytes);
        let mod_env = ReplicationEnvelope::module(
            &world_id,
            source,
            header_version,
            nonce,
            base,
            dir_digest,
            mod_payload.clone(),
        );
        let Some(mod_signed) = SignedReplicationEnvelope::sign(mod_env, &key) else {
            return Err(TestCaseError::fail("expected module envelope to sign".to_owned()));
        };
        let mod_bytes = match mod_signed.encode_frame() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode_frame failed: {err}"))),
        };
        let accepted_mod = match tracker.accept(&mod_bytes) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("module accept failed: {err}"))),
        };
        prop_assert_eq!(accepted_mod.kind, ReplicationKind::Module);
        prop_assert_eq!(accepted_mod.cursor_after, base);
        prop_assert_eq!(accepted_mod.payload, mod_payload);

        // Replaying the prior directory frame must fail frame-chain check.
        prop_assert_eq!(
            tracker.accept(&dir_bytes),
            Err(ReplicationError::FrameChainMismatch)
        );

        let mod_digest = frame_digest(&mod_bytes);
        let term_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            header_version,
            nonce,
            base,
            mod_digest,
        );
        let Some(term_signed) = SignedReplicationEnvelope::sign(term_env, &key) else {
            return Err(TestCaseError::fail("expected terminal envelope to sign".to_owned()));
        };
        let term_bytes = match term_signed.encode_frame() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode_frame failed: {err}"))),
        };
        let accepted_term = match tracker.accept(&term_bytes) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("terminal accept failed: {err}"))),
        };
        prop_assert_eq!(accepted_term.kind, ReplicationKind::Terminal);
        prop_assert_eq!(accepted_term.cursor_after, base);
        prop_assert!(accepted_term.payload.is_empty());
    }

    #[test]
    fn chain_payload_accepts_empty_and_rejects_unterminated(
        ordinal in 0u64..1000u64,
        digest in arb_bytes32(),
        raw in prop::collection::vec(
            prop::num::u8::ANY.prop_filter("non-newline", |&b| b != b'\n'),
            1..=64,
        ),
    ) {
        let cursor = ReplicationCursor { ordinal, digest };
        prop_assert_eq!(chain_payload(cursor, &[]), Ok(cursor));
        prop_assert_eq!(
            chain_payload(cursor, &raw),
            Err(ReplicationError::MalformedPayload)
        );
        prop_assert_eq!(REPLICATION_ENVELOPE_VERSION, 1);
    }
}
