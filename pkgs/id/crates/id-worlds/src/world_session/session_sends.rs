//! Transport-level send helpers shared by the world session driver.

use super::*;
use crate::world::{SendTicket, SessionQueueMetrics};

/// A cancelled session can drop a pending write before the transport
/// returns a status. Release its in-flight bytes on every exit path.
struct PendingSend {
    queue: std::sync::Arc<SessionQueueMetrics>,
    ticket: Option<SendTicket>,
}

impl PendingSend {
    fn enqueue(queue: std::sync::Arc<SessionQueueMetrics>, bytes: u64) -> Self {
        let ticket = Some(queue.enqueue(bytes));
        Self { queue, ticket }
    }

    fn delivered(mut self) {
        if let Some(ticket) = self.ticket.take() {
            self.queue.deliver(ticket);
        }
    }
}

impl Drop for PendingSend {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            self.queue.refuse(ticket);
        }
    }
}

/// A single accounting and deadline path for owned, borrowed and binary frames.
pub(super) enum Outbound<'a> {
    Text(String),
    Shared(&'a str),
    Binary(Vec<u8>),
}

impl Outbound<'_> {
    pub(super) async fn write<I: SessionIo>(self, io: &mut I) -> bool {
        match self {
            Self::Text(frame) => io.send(frame).await,
            Self::Shared(frame) => io.send_shared(frame).await,
            Self::Binary(frame) => io.send_bytes(frame).await,
        }
    }

    async fn metered<I: SessionIo>(self, meter: &WorldMetrics, io: &mut I) -> bool {
        let len = match &self {
            Self::Text(frame) => frame.len(),
            Self::Shared(frame) => frame.len(),
            Self::Binary(frame) => frame.len(),
        };
        if len > MAX_FRAME_BYTES {
            return false;
        }
        let bytes = len as u64;
        let session = io
            .outbound_metrics()
            .map(|queue| PendingSend::enqueue(queue, bytes));
        let world = PendingSend::enqueue(meter.outbound_metrics(), bytes);
        let sent = self.write(io).await;
        if sent {
            meter.add_frame_bytes(bytes);
            world.delivered();
            if let Some(session) = session {
                session.delivered();
            }
        }
        sent
    }
}

pub(super) async fn send_json<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    frame: &impl Serialize,
) -> bool {
    match serde_json::to_string(frame) {
        Ok(encoded) => Outbound::Text(encoded).metered(meter, io).await,
        Err(_) => false,
    }
}

/// Send one already-encoded binary frame, metered like [`send_json`].
pub(super) async fn send_binary<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    frame: Vec<u8>,
) -> bool {
    Outbound::Binary(frame).metered(meter, io).await
}

/// One encoding per visible, unchanged committed event. Never retain a
/// large wire image in the ring. Such frames still pass the wire limit
/// and the same queue accounting as any other text frame.
pub(super) async fn send_live<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    projected: &crate::world::ProjectedLive,
) -> bool {
    const CACHE_LIMIT: usize = 16 * 1024;
    let shown = projected.live();
    let frame = ServerFrame::Event {
        event: &shown.event,
    };
    let mut oversized = None;
    let cached = shown.encoded.get_or_init(|| {
        let text = serde_json::to_string(&frame).ok()?;
        if text.len() > CACHE_LIMIT {
            oversized = Some(text);
            None
        } else {
            Some(text.into_boxed_str())
        }
    });
    if let Some(text) = cached {
        Outbound::Shared(text).metered(meter, io).await
    } else if let Some(text) = oversized {
        Outbound::Text(text).metered(meter, io).await
    } else {
        send_json(meter, io, &frame).await
    }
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
