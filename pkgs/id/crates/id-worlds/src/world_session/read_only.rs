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

    fn set_revocation_flag(
        &mut self,
        revoked: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) {
        self.inner.set_revocation_flag(revoked);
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use proptest::prelude::*;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ScriptedIo {
        inbound: VecDeque<Inbound>,
        accept_send: bool,
        sent: Vec<String>,
        revocation_flag: Option<Arc<AtomicBool>>,
    }

    impl ScriptedIo {
        fn new(inbound: Vec<Inbound>, accept_send: bool) -> Self {
            Self {
                inbound: inbound.into(),
                accept_send,
                sent: Vec::new(),
                revocation_flag: None,
            }
        }
    }

    impl SessionIo for ScriptedIo {
        fn recv(&mut self) -> impl Future<Output = Inbound> + Send {
            std::future::ready(self.inbound.pop_front().unwrap_or(Inbound::Closed))
        }

        fn send(&mut self, frame: String) -> impl Future<Output = bool> + Send {
            if self.accept_send {
                self.sent.push(frame);
            }
            std::future::ready(self.accept_send)
        }

        fn set_revocation_flag(&mut self, revoked: Option<Arc<AtomicBool>>) {
            self.revocation_flag = revoked;
        }
    }

    #[test]
    fn set_revocation_flag_forwards_to_inner_transport() {
        let mut inner = ScriptedIo::new(Vec::new(), true);
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut ro = ReadOnlyIo { inner: &mut inner };
            ro.set_revocation_flag(Some(Arc::clone(&flag)));
        }
        let installed = inner.revocation_flag.as_ref().unwrap();
        flag.store(true, Ordering::SeqCst);
        assert!(installed.load(Ordering::SeqCst));
        {
            let mut ro = ReadOnlyIo { inner: &mut inner };
            ro.set_revocation_flag(None);
        }
        assert!(inner.revocation_flag.is_none());
    }

    proptest! {
        #[test]
        fn every_refused_frame_type_is_intercepted_and_never_delivered(
            idx in 0..READ_ONLY_REFUSED_FRAME_TYPES.len(),
            payload in "[a-zA-Z0-9 _-]{0,48}",
        ) {
            let refused_type = READ_ONLY_REFUSED_FRAME_TYPES[idx];
            let mutating = serde_json::json!({
                "type": refused_type,
                "payload": payload,
            }).to_string();
            let follow_up = serde_json::json!({ "type": "resize", "cols": 80, "rows": 24 }).to_string();

            let mut inner = ScriptedIo::new(
                vec![Inbound::Text(mutating), Inbound::Text(follow_up.clone())],
                true,
            );
            let received = {
                let mut ro = ReadOnlyIo { inner: &mut inner };
                block_on(ro.recv())
            };

            match received {
                Inbound::Text(text) => prop_assert_eq!(text, follow_up),
                other => prop_assert!(false, "expected follow-up text frame, got {:?}", other),
            }
            prop_assert_eq!(inner.sent.len(), 1);
            let refusal: serde_json::Value = serde_json::from_str(&inner.sent[0]).unwrap();
            prop_assert_eq!(refusal["type"].as_str(), Some("error"));
            let msg = refusal["message"].as_str().unwrap();
            prop_assert!(msg.contains(refused_type));
        }

        #[test]
        fn non_refused_and_non_json_frames_pass_through_without_refusal(
            suffix in "[a-z0-9_]{1,20}",
            raw_non_json in "[a-zA-Z0-9 :;-]{1,32}",
        ) {
            let frame_type = format!("read_only_safe_{suffix}");
            let safe_json = serde_json::json!({ "type": frame_type }).to_string();

            let mut inner = ScriptedIo::new(
                vec![Inbound::Text(safe_json.clone()), Inbound::Text(raw_non_json.clone())],
                true,
            );
            let (first, second) = {
                let mut ro = ReadOnlyIo { inner: &mut inner };
                (block_on(ro.recv()), block_on(ro.recv()))
            };

            match first {
                Inbound::Text(text) => prop_assert_eq!(text, safe_json),
                other => prop_assert!(false, "expected safe JSON pass-through, got {:?}", other),
            }
            match second {
                Inbound::Text(text) => prop_assert_eq!(text, raw_non_json),
                other => prop_assert!(false, "expected raw text pass-through, got {:?}", other),
            }
            prop_assert!(inner.sent.is_empty());
        }

        #[test]
        fn failed_refusal_send_closes_session_immediately(
            idx in 0..READ_ONLY_REFUSED_FRAME_TYPES.len(),
        ) {
            let refused_type = READ_ONLY_REFUSED_FRAME_TYPES[idx];
            let mutating = serde_json::json!({ "type": refused_type }).to_string();
            let trailing = serde_json::json!({ "type": "resize" }).to_string();

            let mut inner = ScriptedIo::new(
                vec![Inbound::Text(mutating), Inbound::Text(trailing)],
                false,
            );
            let received = {
                let mut ro = ReadOnlyIo { inner: &mut inner };
                block_on(ro.recv())
            };
            prop_assert!(matches!(received, Inbound::Closed));
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use proptest::prelude::*;

    use super::*;

    #[derive(Debug, Default)]
    struct MockIo {
        inbound: VecDeque<Inbound>,
        sent: Vec<String>,
        revoked_flag: Option<Arc<AtomicBool>>,
    }

    impl SessionIo for MockIo {
        fn recv(&mut self) -> impl std::future::Future<Output = Inbound> + Send {
            let next = self.inbound.pop_front().unwrap_or(Inbound::Closed);
            std::future::ready(next)
        }

        fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
            self.sent.push(frame);
            std::future::ready(true)
        }

        fn set_revocation_flag(&mut self, revoked: Option<Arc<AtomicBool>>) {
            self.revoked_flag = revoked;
        }
    }

    proptest! {
        #[test]
        fn prop_refused_frame_types_are_sorted_and_unique(_unit in Just(())) {
            prop_assert!(!READ_ONLY_REFUSED_FRAME_TYPES.is_empty());
            prop_assert!(
                READ_ONLY_REFUSED_FRAME_TYPES
                    .windows(2)
                    .all(|w| w[0] < w[1])
            );
        }

        #[test]
        fn prop_read_only_io_refuses_mutating_frames_and_passes_next_view_frame(
            refused_idx in 0..READ_ONLY_REFUSED_FRAME_TYPES.len(),
            payload in "[a-zA-Z0-9_ ]{0,32}",
            cols in 1u16..=400,
            rows in 1u16..=200,
        ) {
            let frame_type = READ_ONLY_REFUSED_FRAME_TYPES[refused_idx];
            let mutating = serde_json::json!({
                "type": frame_type,
                "payload": payload,
            })
            .to_string();
            let view_only = serde_json::json!({
                "type": "resize",
                "cols": cols,
                "rows": rows,
            })
            .to_string();

            let mut mock = MockIo::default();
            mock.inbound.push_back(Inbound::Text(mutating));
            mock.inbound.push_back(Inbound::Text(view_only.clone()));

            let received = {
                let mut ro = ReadOnlyIo { inner: &mut mock };
                let flag = Arc::new(AtomicBool::new(true));
                ro.set_revocation_flag(Some(Arc::clone(&flag)));
                futures_lite::future::block_on(ro.recv())
            };

            match received {
                Inbound::Text(text) => prop_assert_eq!(text, view_only),
                other => prop_assert!(false, "expected view-only frame, got {other:?}"),
            }
            prop_assert_eq!(mock.sent.len(), 1);
            let err_frame: serde_json::Value = serde_json::from_str(&mock.sent[0]).unwrap();
            prop_assert_eq!(err_frame["type"].as_str(), Some("error"));
            let msg = err_frame["message"].as_str().unwrap_or("");
            prop_assert!(msg.contains(frame_type));
            prop_assert!(msg.contains("#18621"));
            prop_assert!(
                mock.revoked_flag
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::Relaxed))
            );
        }

        #[test]
        fn prop_read_only_io_passes_through_non_refused_and_non_json_frames(
            frame_type in "[a-z_]{1,24}",
            raw_garbage in r#"[^{}\[\]\"a-z]{1,24}"#,
        ) {
            prop_assume!(!READ_ONLY_REFUSED_FRAME_TYPES.contains(&frame_type.as_str()));
            let allowed = serde_json::json!({ "type": frame_type }).to_string();

            let mut mock = MockIo::default();
            mock.inbound.push_back(Inbound::Text(allowed.clone()));
            mock.inbound.push_back(Inbound::Text(raw_garbage.clone()));

            let (first, second) = {
                let mut ro = ReadOnlyIo { inner: &mut mock };
                let first = futures_lite::future::block_on(ro.recv());
                let second = futures_lite::future::block_on(ro.recv());
                (first, second)
            };

            match first {
                Inbound::Text(text) => prop_assert_eq!(text, allowed),
                other => prop_assert!(false, "expected allowed frame, got {other:?}"),
            }
            match second {
                Inbound::Text(text) => prop_assert_eq!(text, raw_garbage),
                other => prop_assert!(false, "expected raw frame, got {other:?}"),
            }
            prop_assert!(mock.sent.is_empty());
        }
    }
}
