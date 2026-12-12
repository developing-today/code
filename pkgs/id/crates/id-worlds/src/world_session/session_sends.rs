//! Transport-level send helpers shared by the world session driver.

use super::*;

pub(super) async fn send_json<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    frame: &impl Serialize,
) -> bool {
    match serde_json::to_string(frame) {
        Ok(encoded) if encoded.len() <= MAX_FRAME_BYTES => {
            let bytes = encoded.len() as u64;
            let session_queue = io.outbound_metrics();
            let session_ticket = session_queue.as_ref().map(|metrics| metrics.enqueue(bytes));
            let world_queue = meter.outbound_metrics();
            let world_ticket = world_queue.enqueue(bytes);
            let sent = io.send(encoded).await;
            if sent {
                meter.add_frame_bytes(bytes);
                world_queue.deliver(world_ticket);
                if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
                    metrics.deliver(ticket);
                }
            } else {
                world_queue.refuse(world_ticket);
                if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
                    metrics.refuse(ticket);
                }
            }
            sent
        }
        _ => false,
    }
}

/// Send one already-encoded binary frame, metered like [`send_json`].
pub(super) async fn send_binary<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    frame: Vec<u8>,
) -> bool {
    if frame.len() > MAX_FRAME_BYTES {
        return false;
    }
    let bytes = frame.len() as u64;
    let session_queue = io.outbound_metrics();
    let session_ticket = session_queue.as_ref().map(|metrics| metrics.enqueue(bytes));
    let world_queue = meter.outbound_metrics();
    let world_ticket = world_queue.enqueue(bytes);
    let sent = io.send_bytes(frame).await;
    if sent {
        meter.add_frame_bytes(bytes);
        world_queue.deliver(world_ticket);
        if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
            metrics.deliver(ticket);
        }
    } else {
        world_queue.refuse(world_ticket);
        if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
            metrics.refuse(ticket);
        }
    }
    sent
}

/// Answer a chat the participant's abuse bucket refused (#20616) with
/// code `rate_limited`, the refusal's reason and retry delay in the
/// message, and `retryable` set when the refusal offers a retry.
pub(super) async fn send_chat_refusal<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    error: &anyhow::Error,
) -> bool {
    let retryable = error
        .downcast_ref::<crate::abuse::RefusalError>()
        .map(|refusal| refusal.0.retry_after_ms.is_some());
    let message = format!("chat {error}");
    send_json(
        meter,
        io,
        &ServerFrame::Error {
            message: &message,
            code: Some("rate_limited"),
            retryable,
        },
    )
    .await
}

pub(super) async fn send_error<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    message: &str,
) -> bool {
    send_error_with_code(meter, io, None, message).await
}

/// An error frame carrying a stable denial `code` (design #835 §5).
/// Existing errors pass `None`, so their serialized shape is unchanged.
pub(super) async fn send_error_with_code<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    code: Option<&str>,
    message: &str,
) -> bool {
    send_json(
        meter,
        io,
        &ServerFrame::Error {
            message,
            code,
            retryable: None,
        },
    )
    .await
}

pub(super) async fn send_delegation<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    result: anyhow::Result<(Participant, JoinCapability)>,
) -> bool {
    match result {
        Ok((participant, capability)) => {
            let delegated = InviteResponse {
                capability: capability.expose().to_owned(),
                participant_id: participant.id,
                display_name: participant.display_name,
            };
            send_json(meter, io, &ServerFrame::Invite(&delegated)).await
        }
        Err(_) => send_error(meter, io, "delegation denied").await,
    }
}

pub(crate) fn enqueue_all(
    queue: &mut crate::envelope_outbox::Outbox,
    outbound: Vec<crate::directory_view::Outbound>,
) -> anyhow::Result<Vec<String>> {
    queue.enqueue_many(
        outbound
            .into_iter()
            .map(|crate::directory_view::Outbound { target, payload }| (target, payload))
            .collect(),
    )
}

pub(crate) fn withdraw_all(queue: &mut crate::envelope_outbox::Outbox, keys: &[String]) {
    for key in keys {
        if let Err(withdrawn) = queue.withdraw(key) {
            tracing::error!("{key} stays queued though its change was refused: {withdrawn:#}");
        }
    }
}
