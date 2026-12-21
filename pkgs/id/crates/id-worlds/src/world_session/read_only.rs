//! Read-only carrier join wrapper (split from the parent module,
//! #19013): the [`SessionIo`] wrapper that answers mutating client
//! frames with a named refusal on a below-minimum carrier join
//! (#18621), plus the frame-type tags it refuses. No behavior or
//! public-path change: the parent imports the wrapper back.

use super::*;

/// Frame `type` tags that mutate world or session state. A read-only
/// carrier session (#18621) refuses each of these with a named reason
/// instead of delivering it; view-only frames (`resize`,
/// `screen_subscribe`, reads) pass through.
const READ_ONLY_REFUSED_FRAME_TYPES: &[&str] = &[
    "add_tag",
    "attenuate",
    "cancel_schedule",
    "chat",
    "clear_world_lock",
    "compile",
    "create_world",
    "delegate_to_friend",
    "force_cross_world_write",
    "form_result",
    "input",
    "install_begin",
    "install_chunk",
    "install_finish",
    "invite",
    "paste",
    "pointer",
    "remove_tag",
    "set_caps_ceiling",
    "set_cross_world_write",
    "set_execution_profile",
    "set_file_scope",
    "set_isolation",
    "set_presentation_policy",
    "set_schedule",
    "set_world_lock",
    "update_caps",
];

/// [`SessionIo`] wrapper enforcing a read-only carrier join (#18621):
/// mutating client frames are answered with an `error` frame naming the
/// refusal and are never delivered to the session.
pub(crate) struct ReadOnlyIo<'a, I> {
    pub(crate) inner: &'a mut I,
}

impl<I: SessionIo> SessionIo for ReadOnlyIo<'_, I> {
    fn recv(&mut self) -> impl std::future::Future<Output = Inbound> + Send {
        async move {
            loop {
                match self.inner.recv().await {
                    Inbound::Text(text) => {
                        let frame_type = serde_json::from_str::<serde_json::Value>(&text)
                            .ok()
                            .as_ref()
                            .and_then(|value| value.get("type"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned);
                        if let Some(frame_type) = frame_type
                            && READ_ONLY_REFUSED_FRAME_TYPES.contains(&frame_type.as_str())
                        {
                            let refusal = serde_json::json!({
                                "type": "error",
                                "message": format!(
                                    "read-only carrier session: '{frame_type}' frames are \
                                     refused — this join arrived on a carrier below the \
                                     world's minimum tier for writes (#18621)"
                                ),
                            });
                            if !self.inner.send(refusal.to_string()).await {
                                return Inbound::Closed;
                            }
                            continue;
                        }
                        return Inbound::Text(text);
                    }
                    inbound => return inbound,
                }
            }
        }
    }

    fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
        self.inner.send(frame)
    }

    fn send_shared(&mut self, frame: &str) -> impl std::future::Future<Output = bool> + Send {
        self.inner.send_shared(frame)
    }

    fn supports_bytes(&self) -> bool {
        self.inner.supports_bytes()
    }

    fn send_bytes(&mut self, frame: Vec<u8>) -> impl std::future::Future<Output = bool> + Send {
        self.inner.send_bytes(frame)
    }

    fn mark_authorized(&mut self) {
        self.inner.mark_authorized();
    }

    fn authenticated_caller_account(&self) -> Option<&str> {
        self.inner.authenticated_caller_account()
    }

    fn authenticated_caller_jurisdiction(&self) -> Option<&str> {
        self.inner.authenticated_caller_jurisdiction()
    }

    fn outbound_metrics(&self) -> Option<std::sync::Arc<crate::world::SessionQueueMetrics>> {
        self.inner.outbound_metrics()
    }
}
