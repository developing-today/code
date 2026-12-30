//! Core framework atomic abuse-evaluator tier isolation and refusal rollback tests
//! for `id-core` (Refs #4403, #3447).

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BucketLimits, RefusalReason};

fn sample_policy() -> AbusePolicy {
    AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 2,
            frame_burst: 2,
            bytes_per_sec: 256,
            byte_burst: 256,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 1,
            frame_burst: 1,
            bytes_per_sec: 64,
            byte_burst: 64,
        },
        max_connections_per_peer: 4,
    }
}

#[test]
fn pre_authorization_and_authorized_tiers_isolate_burst_and_counters() -> Result<(), String> {
    let local = [0_u8; 32];
    let guest_peer = [1_u8; 32];
    let authed_peer = [2_u8; 32];
    let mut eval = AbuseEvaluator::new(sample_policy(), local);

    // Oversize pre-auth frame fails atomically without creating or incrementing counters.
    match eval.check_frame_and_bytes(guest_peer, false, 65, 1_000) {
        Err(refusal) if refusal.reason == RefusalReason::RequestTooLarge => {}
        other => return Err(format!("expected RequestTooLarge for guest, got {other:?}")),
    }
    if eval.counters().get(&local, &guest_peer).is_some() {
        return Err("oversize pre-auth refusal unexpectedly created peer counter".to_owned());
    }

    // Exact pre-auth byte burst succeeds; second frame at same timestamp is rate-limited.
    eval.check_frame_and_bytes(guest_peer, false, 64, 1_000)
        .map_err(|err| format!("valid 64B pre-auth frame refused: {err:?}"))?;
    match eval.check_frame_and_bytes(guest_peer, false, 1, 1_000) {
        Err(refusal) if refusal.reason == RefusalReason::RateLimited => {}
        other => {
            return Err(format!(
                "expected RateLimited on 2nd guest frame, got {other:?}"
            ));
        }
    }

    // Authorized peer uses the higher tier independently at the same timestamp.
    eval.check_frame_and_bytes(authed_peer, true, 128, 1_000)
        .map_err(|err| format!("1st authorized frame refused: {err:?}"))?;
    eval.check_frame_and_bytes(authed_peer, true, 128, 1_000)
        .map_err(|err| format!("2nd authorized frame refused: {err:?}"))?;
    match eval.check_frame_and_bytes(authed_peer, true, 1, 1_000) {
        Err(refusal) if refusal.reason == RefusalReason::RateLimited => {}
        other => {
            return Err(format!(
                "expected RateLimited on 3rd authorized frame, got {other:?}"
            ));
        }
    }

    let guest_c = eval
        .counters()
        .get(&local, &guest_peer)
        .ok_or_else(|| "missing guest peer counter".to_owned())?;
    let authed_c = eval
        .counters()
        .get(&local, &authed_peer)
        .ok_or_else(|| "missing authorized peer counter".to_owned())?;
    if guest_c.frames != 1 || guest_c.bytes != 64 || authed_c.frames != 2 || authed_c.bytes != 256 {
        return Err(format!(
            "unexpected counter totals: guest=({}, {}), authed=({}, {})",
            guest_c.frames, guest_c.bytes, authed_c.frames, authed_c.bytes
        ));
    }
    Ok(())
}

#[test]
fn repeated_oversize_refusals_preserve_frame_tokens_across_independent_peers() -> Result<(), String>
{
    let local = [9_u8; 32];
    let peer_a = [10_u8; 32];
    let peer_b = [11_u8; 32];
    let mut eval = AbuseEvaluator::new(sample_policy(), local);

    // Repeated oversize frames from peer_a must never drain its frame burst.
    for _ in 0..3 {
        match eval.check_frame_and_bytes(peer_a, true, 300, 2_000) {
            Err(refusal) if refusal.reason == RefusalReason::RequestTooLarge => {}
            other => {
                return Err(format!(
                    "expected RequestTooLarge for peer_a, got {other:?}"
                ));
            }
        }
    }
    if eval.counters().get(&local, &peer_a).is_some() {
        return Err("oversize refusals mutated peer_a counters".to_owned());
    }

    // Exhaust peer_b completely; peer_a must still retain its full authorized burst.
    eval.check_frame_and_bytes(peer_b, true, 200, 2_000)
        .map_err(|err| format!("peer_b frame 1 refused: {err:?}"))?;
    eval.check_frame_and_bytes(peer_b, true, 56, 2_000)
        .map_err(|err| format!("peer_b frame 2 refused: {err:?}"))?;
    match eval.check_frame_and_bytes(peer_b, true, 1, 2_000) {
        Err(refusal) if refusal.reason == RefusalReason::RateLimited => {}
        other => return Err(format!("expected peer_b RateLimited, got {other:?}")),
    }

    eval.check_frame_and_bytes(peer_a, true, 50, 2_000)
        .map_err(|err| format!("peer_a valid frame refused after peer_b exhaustion: {err:?}"))?;
    let c_a = eval
        .counters()
        .get(&local, &peer_a)
        .ok_or_else(|| "missing peer_a counter".to_owned())?;
    if c_a.frames != 1 || c_a.bytes != 50 {
        return Err(format!(
            "unexpected peer_a counter: frames={}, bytes={}",
            c_a.frames, c_a.bytes
        ));
    }
    Ok(())
}
