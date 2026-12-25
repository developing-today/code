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
        let Ok(bytes) = u64::try_from(len) else {
            return false;
        };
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
        // Coded so a joined shell shows the refusal and keeps the
        // session (#32141).
        Err(_) => {
            send_error_with_code(
                meter,
                io,
                Some(super::DELEGATION_FAILED_CODE),
                "delegation denied",
            )
            .await
        }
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
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use proptest::prelude::*;
    use std::future::Future;
    use std::sync::Arc;

    struct MockSessionIo {
        accept_text: bool,
        accept_bytes: bool,
        queue: Option<Arc<SessionQueueMetrics>>,
        sent_text: Vec<String>,
        sent_binary: Vec<Vec<u8>>,
    }

    impl MockSessionIo {
        fn new(accept_text: bool, accept_bytes: bool, with_queue: bool) -> Self {
            Self {
                accept_text,
                accept_bytes,
                queue: with_queue.then(|| Arc::new(SessionQueueMetrics::default())),
                sent_text: Vec::new(),
                sent_binary: Vec::new(),
            }
        }
    }

    impl SessionIo for MockSessionIo {
        fn recv(&mut self) -> impl Future<Output = Inbound> + Send {
            std::future::ready(Inbound::Closed)
        }

        fn send(&mut self, frame: String) -> impl Future<Output = bool> + Send {
            let ok = self.accept_text;
            if ok {
                self.sent_text.push(frame);
            }
            std::future::ready(ok)
        }

        fn supports_bytes(&self) -> bool {
            self.accept_bytes
        }

        fn send_bytes(&mut self, frame: Vec<u8>) -> impl Future<Output = bool> + Send {
            let ok = self.accept_bytes;
            if ok {
                self.sent_binary.push(frame);
            }
            std::future::ready(ok)
        }

        fn outbound_metrics(&self) -> Option<Arc<SessionQueueMetrics>> {
            self.queue.clone()
        }
    }

    proptest! {
        #[test]
        fn outbound_text_delivery_and_refusal_accounting(
            payload in "[a-zA-Z0-9 _-]{0,256}",
            accept in any::<bool>(),
            shared in any::<bool>(),
        ) {
            let meter = WorldMetrics::default();
            let mut io = MockSessionIo::new(accept, false, true);
            let expected_bytes = payload.len() as u64;

            let sent = block_on(async {
                if shared {
                    Outbound::Shared(&payload).metered(&meter, &mut io).await
                } else {
                    Outbound::Text(payload.clone()).metered(&meter, &mut io).await
                }
            });

            prop_assert_eq!(sent, accept);
            let world = meter.outbound_metrics().snapshot();
            let session = io.queue.as_ref().unwrap().snapshot();
            for snap in [world, session] {
                prop_assert_eq!(snap.queued_frames, 0);
                prop_assert_eq!(snap.queued_bytes, 0);
                if accept {
                    prop_assert_eq!(snap.delivered_frames, 1);
                    prop_assert_eq!(snap.delivered_bytes, expected_bytes);
                    prop_assert_eq!(snap.refused_frames, 0);
                } else {
                    prop_assert_eq!(snap.delivered_frames, 0);
                    prop_assert_eq!(snap.delivered_bytes, 0);
                    prop_assert_eq!(snap.refused_frames, 1);
                }
            }
            if accept {
                prop_assert_eq!(io.sent_text, vec![payload]);
            } else {
                prop_assert!(io.sent_text.is_empty());
            }
        }

        #[test]
        fn send_binary_respects_max_frame_bytes_and_accounting(
            payload in proptest::collection::vec(any::<u8>(), 0..=256),
            accept_bytes in any::<bool>(),
        ) {
            let meter = WorldMetrics::default();
            let mut io = MockSessionIo::new(false, accept_bytes, true);
            let expected_bytes = payload.len() as u64;

            let sent = block_on(send_binary(&meter, &mut io, payload.clone()));
            prop_assert_eq!(sent, accept_bytes);

            let world = meter.outbound_metrics().snapshot();
            let session = io.queue.as_ref().unwrap().snapshot();
            for snap in [world, session] {
                prop_assert_eq!(snap.queued_frames, 0);
                prop_assert_eq!(snap.queued_bytes, 0);
                if accept_bytes {
                    prop_assert_eq!(snap.delivered_frames, 1);
                    prop_assert_eq!(snap.delivered_bytes, expected_bytes);
                    prop_assert_eq!(snap.refused_frames, 0);
                } else {
                    prop_assert_eq!(snap.delivered_frames, 0);
                    prop_assert_eq!(snap.delivered_bytes, 0);
                    prop_assert_eq!(snap.refused_frames, 1);
                }
            }
            if accept_bytes {
                prop_assert_eq!(io.sent_binary, vec![payload]);
            } else {
                prop_assert!(io.sent_binary.is_empty());
            }
        }

        #[test]
        fn oversized_binary_frame_is_rejected_before_enqueue(extra in 1usize..=64) {
            let meter = WorldMetrics::default();
            let mut io = MockSessionIo::new(true, true, true);
            let oversized = vec![0u8; MAX_FRAME_BYTES + extra];

            let sent = block_on(send_binary(&meter, &mut io, oversized));
            prop_assert!(!sent);
            prop_assert!(io.sent_binary.is_empty());

            let world = meter.outbound_metrics().snapshot();
            let session = io.queue.as_ref().unwrap().snapshot();
            for snap in [world, session] {
                prop_assert_eq!(snap.queued_frames, 0);
                prop_assert_eq!(snap.queued_bytes, 0);
                prop_assert_eq!(snap.delivered_frames, 0);
                prop_assert_eq!(snap.refused_frames, 0);
            }
        }

        #[test]
        fn pending_send_drop_on_cancel_releases_in_flight_bytes(
            bytes in 0u64..=1_000_000_000,
            deliver in any::<bool>(),
        ) {
            let queue = Arc::new(SessionQueueMetrics::default());
            let pending = PendingSend::enqueue(Arc::clone(&queue), bytes);
            let mid = queue.snapshot();
            prop_assert_eq!(mid.queued_frames, 1);
            prop_assert_eq!(mid.queued_bytes, bytes);
            prop_assert!(mid.max_queued_bytes >= bytes);

            if deliver {
                pending.delivered();
            } else {
                drop(pending);
            }

            let after = queue.snapshot();
            prop_assert_eq!(after.queued_frames, 0);
            prop_assert_eq!(after.queued_bytes, 0);
            if deliver {
                prop_assert_eq!(after.delivered_frames, 1);
                prop_assert_eq!(after.delivered_bytes, bytes);
                prop_assert_eq!(after.refused_frames, 0);
            } else {
                prop_assert_eq!(after.delivered_frames, 0);
                prop_assert_eq!(after.delivered_bytes, 0);
                prop_assert_eq!(after.refused_frames, 1);
            }
        }

        #[test]
        fn send_error_with_code_preserves_wire_shape_and_accounting(
            code in proptest::option::of("[a-z_]{1,24}"),
            message in "[a-zA-Z0-9 :._-]{0,128}",
        ) {
            let meter = WorldMetrics::default();
            let mut io = MockSessionIo::new(true, false, true);

            let sent = block_on(send_error_with_code(&meter, &mut io, code.as_deref(), &message));
            prop_assert!(sent);
            prop_assert_eq!(io.sent_text.len(), 1);

            let raw = &io.sent_text[0];
            let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
            prop_assert_eq!(parsed["type"].as_str(), Some("error"));
            prop_assert_eq!(parsed["message"].as_str(), Some(message.as_str()));
            prop_assert_eq!(parsed.get("code").and_then(serde_json::Value::as_str), code.as_deref());

            let snap = meter.outbound_metrics().snapshot();
            prop_assert_eq!(snap.delivered_frames, 1);
            prop_assert_eq!(snap.delivered_bytes, raw.len() as u64);
        }
    }
}
