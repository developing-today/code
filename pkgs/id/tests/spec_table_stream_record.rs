//! Spec-derived test table: `stream_record` canonical codecs and lifecycle (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/stream_record.rs`:
//! - `StreamState` tokens round-trip cleanly; `Completed`, `Aborted`, and `Expired`
//!   are terminal, while `Open`, `Paused`, and `Finalizing` are non-terminal.
//! - `TerminalKind` tokens round-trip and map onto their matching terminal `StreamState`;
//!   `TerminalRecord::unsigned` requires `final_ref.is_some()` iff `kind == Completed`
//!   (`StreamError::FinalRefMismatch` otherwise).
//! - `StreamDescriptor`, `ChunkRecord`, and `TerminalRecord` round-trip through
//!   `canonical_bytes()` / `decode()`.
//! - `StreamLifecycle` enforces chunk stream/scope/signer/signature/sequence/chain
//!   checks, idempotent duplicate replay (`AppendOutcome::Duplicate`), conflicting
//!   sequence rejection (`SequenceConflict`), state transitions (`pause`, `resume`,
//!   `begin_finalize`, `complete`, `abort`, `expire`), terminal immutability
//!   (`StreamError::Terminal`), and `resolve()` semantics.
//!
//! Coverage statement: covers token/terminal tables, canonical round-trips, chunk
//! append guard ordering, pause/resume/finalize/complete lifecycle, and abort/expire
//! terminal paths.

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    AppendOutcome, CHUNK_DOMAIN_PREFIX, ChunkRecord, NamespaceId, Resolution, STREAM_ADDRESS_TAG,
    STREAM_FORMAT_VERSION, StreamDescriptor, StreamError, StreamLifecycle, StreamState,
    TERMINAL_DOMAIN_PREFIX, TerminalKind, TerminalRecord,
};

const RAW_PROFILE: HashProfile = HashProfile::RawBlake3_256;

fn creator_key() -> SigningKey {
    SigningKey::from_bytes(&[0x11; 32])
}

fn outsider_key() -> SigningKey {
    SigningKey::from_bytes(&[0x22; 32])
}

#[test]
fn spec_table_constants_state_and_terminal_kind_tokens() {
    assert_eq!(STREAM_FORMAT_VERSION, 1);
    assert_eq!(CHUNK_DOMAIN_PREFIX, b"id/stream-chunk/v1\0");
    assert_eq!(TERMINAL_DOMAIN_PREFIX, b"id/stream-terminal/v1\0");
    assert_eq!(STREAM_ADDRESS_TAG, b"id-stream");

    let state_cases: [(StreamState, &str, bool); 6] = [
        (StreamState::Open, "open", false),
        (StreamState::Paused, "paused", false),
        (StreamState::Finalizing, "finalizing", false),
        (StreamState::Completed, "completed", true),
        (StreamState::Aborted, "aborted", true),
        (StreamState::Expired, "expired", true),
    ];
    for (state, token, terminal) in state_cases {
        assert_eq!(state.token(), token);
        assert_eq!(StreamState::from_token(token), Some(state));
        assert_eq!(state.is_terminal(), terminal);
    }
    assert_eq!(StreamState::from_token("closed"), None);

    let kind_cases: [(TerminalKind, &str, StreamState); 3] = [
        (TerminalKind::Completed, "completed", StreamState::Completed),
        (TerminalKind::Aborted, "aborted", StreamState::Aborted),
        (TerminalKind::Expired, "expired", StreamState::Expired),
    ];
    for (kind, token, lands) in kind_cases {
        assert_eq!(kind.token(), token);
        assert_eq!(TerminalKind::from_token(token), Some(kind));
        assert_eq!(kind.lands_in(), lands);
    }
    assert_eq!(TerminalKind::from_token("cancelled"), None);
}

#[test]
fn spec_table_terminal_final_ref_and_canonical_roundtrip() -> Result<(), Box<dyn std::error::Error>>
{
    let key = creator_key();
    let ns = NamespaceId::new([0xaa; 32]);
    let desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        1_760_000_000,
    )?;

    let desc_bytes = desc.canonical_bytes()?;
    assert_eq!(StreamDescriptor::decode(&desc_bytes)?, desc);

    let final_payload = PayloadId::of(RAW_PROFILE, b"final-manifest")?;
    let final_cid = *final_payload.content_id();

    assert_eq!(
        TerminalRecord::unsigned(TerminalKind::Completed, desc.stream_id, None),
        Err(StreamError::FinalRefMismatch)
    );
    assert_eq!(
        TerminalRecord::unsigned(TerminalKind::Aborted, desc.stream_id, Some(final_cid)),
        Err(StreamError::FinalRefMismatch)
    );
    assert_eq!(
        TerminalRecord::unsigned(TerminalKind::Expired, desc.stream_id, Some(final_cid)),
        Err(StreamError::FinalRefMismatch)
    );

    let completed =
        TerminalRecord::unsigned(TerminalKind::Completed, desc.stream_id, Some(final_cid))?
            .sign(&key)?;
    assert_eq!(completed.verify_signature(), Ok(()));
    let term_bytes = completed.canonical_bytes()?;
    assert_eq!(TerminalRecord::decode(&term_bytes)?, completed);
    Ok(())
}

#[test]
fn spec_table_lifecycle_chunks_guards_and_completion() -> Result<(), Box<dyn std::error::Error>> {
    let key = creator_key();
    let bad_key = outsider_key();
    let ns = NamespaceId::new([0xbb; 32]);
    let scope = b"tenant:alpha".to_vec();
    let desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        1_760_000_100,
    )?;
    let sid = desc.stream_id;

    let mut lc = StreamLifecycle::new(desc, scope.clone(), None)?;
    assert_eq!(lc.state(), StreamState::Open);
    assert_eq!(
        lc.resolve(),
        Resolution::Live {
            state: StreamState::Open
        }
    );

    let p0 = PayloadId::of(RAW_PROFILE, b"chunk-0")?;
    let p0_alt = PayloadId::of(RAW_PROFILE, b"chunk-0-equivocation")?;
    let p1 = PayloadId::of(RAW_PROFILE, b"chunk-1")?;

    let c0 = ChunkRecord::unsigned(sid, scope.clone(), 0, None, &p0, "application/octet-stream")?
        .sign(&key)?;
    let c0_bytes = c0.canonical_bytes()?;
    assert_eq!(ChunkRecord::decode(&c0_bytes)?, c0);

    // Append seq 0, then idempotent duplicate, then equivocation conflict.
    assert_eq!(lc.append_chunk(&c0)?, AppendOutcome::Appended);
    assert_eq!(lc.append_chunk(&c0)?, AppendOutcome::Duplicate);

    let c0_conflict = ChunkRecord::unsigned(
        sid,
        scope.clone(),
        0,
        None,
        &p0_alt,
        "application/octet-stream",
    )?
    .sign(&key)?;
    assert_eq!(
        lc.append_chunk(&c0_conflict),
        Err(StreamError::SequenceConflict { sequence: 0 })
    );

    let head0 = c0.record_id()?;
    assert_eq!(lc.last_record_id(), Some(head0));

    // Scope mismatch, unauthorized signer, bad signature, sequence gap, chain break.
    let bad_scope = ChunkRecord::unsigned(
        sid,
        b"tenant:other".to_vec(),
        1,
        Some(head0),
        &p1,
        "application/octet-stream",
    )?
    .sign(&key)?;
    assert_eq!(lc.append_chunk(&bad_scope), Err(StreamError::ScopeMismatch));

    let unauth = ChunkRecord::unsigned(
        sid,
        scope.clone(),
        1,
        Some(head0),
        &p1,
        "application/octet-stream",
    )?
    .sign(&bad_key)?;
    assert_eq!(
        lc.append_chunk(&unauth),
        Err(StreamError::UnauthorizedSigner)
    );

    let mut bad_sig = ChunkRecord::unsigned(
        sid,
        scope.clone(),
        1,
        Some(head0),
        &p1,
        "application/octet-stream",
    )?
    .sign(&key)?;
    bad_sig.signature[0] ^= 0xff;
    assert_eq!(lc.append_chunk(&bad_sig), Err(StreamError::BadSignature));

    let gap = ChunkRecord::unsigned(
        sid,
        scope.clone(),
        2,
        Some(head0),
        &p1,
        "application/octet-stream",
    )?
    .sign(&key)?;
    assert_eq!(
        lc.append_chunk(&gap),
        Err(StreamError::SequenceGap {
            expected: 1,
            found: 2,
        })
    );

    let broken_chain =
        ChunkRecord::unsigned(sid, scope.clone(), 1, None, &p1, "application/octet-stream")?
            .sign(&key)?;
    assert_eq!(lc.append_chunk(&broken_chain), Err(StreamError::ChainBreak));

    // Pause blocks chunks; resume re-opens; finalize -> complete lands final_ref.
    lc.pause()?;
    assert_eq!(lc.state(), StreamState::Paused);
    let c1 = ChunkRecord::unsigned(sid, scope, 1, Some(head0), &p1, "application/octet-stream")?
        .sign(&key)?;
    assert_eq!(
        lc.append_chunk(&c1),
        Err(StreamError::NotOpen {
            state: StreamState::Paused,
        })
    );
    assert_eq!(
        lc.begin_finalize(),
        Err(StreamError::BadTransition {
            from: StreamState::Paused,
            action: "finalize",
        })
    );

    lc.resume()?;
    assert_eq!(lc.append_chunk(&c1)?, AppendOutcome::Appended);
    assert_eq!(lc.chain().len(), 2);

    lc.begin_finalize()?;
    assert_eq!(lc.state(), StreamState::Finalizing);

    let final_cid = *PayloadId::of(RAW_PROFILE, b"stream-final")?.content_id();
    let done =
        TerminalRecord::unsigned(TerminalKind::Completed, sid, Some(final_cid))?.sign(&key)?;
    lc.complete(done)?;
    assert_eq!(lc.state(), StreamState::Completed);
    assert_eq!(
        lc.resolve(),
        Resolution::Completed {
            final_id: final_cid
        }
    );
    assert_eq!(lc.pause(), Err(StreamError::Terminal));
    Ok(())
}

#[test]
fn spec_table_lifecycle_abort_and_expire_terminal_paths() -> Result<(), Box<dyn std::error::Error>>
{
    let key = creator_key();
    let ns = NamespaceId::new([0xcc; 32]);
    let scope = b"tenant:beta".to_vec();

    let desc_abort = StreamDescriptor::open(
        ns,
        "text/plain",
        key.verifying_key().to_bytes(),
        1_760_000_200,
    )?;
    let abort_sid = desc_abort.stream_id;
    let mut lc_abort = StreamLifecycle::new(desc_abort, scope.clone(), None)?;
    let abort_rec = TerminalRecord::unsigned(TerminalKind::Aborted, abort_sid, None)?.sign(&key)?;
    lc_abort.abort(abort_rec)?;
    assert_eq!(
        lc_abort.resolve(),
        Resolution::Live {
            state: StreamState::Aborted,
        }
    );
    assert_eq!(lc_abort.resume(), Err(StreamError::Terminal));

    let desc_exp = StreamDescriptor::open(
        ns,
        "text/plain",
        key.verifying_key().to_bytes(),
        1_760_000_300,
    )?;
    let exp_sid = desc_exp.stream_id;
    let mut lc_exp = StreamLifecycle::new(desc_exp, scope, None)?;
    lc_exp.pause()?;
    let exp_rec = TerminalRecord::unsigned(TerminalKind::Expired, exp_sid, None)?.sign(&key)?;
    lc_exp.expire(exp_rec)?;
    assert_eq!(
        lc_exp.resolve(),
        Resolution::Live {
            state: StreamState::Expired,
        }
    );
    assert_eq!(lc_exp.begin_finalize(), Err(StreamError::Terminal));
    Ok(())
}
