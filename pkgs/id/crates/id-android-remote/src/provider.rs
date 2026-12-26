//! The phone as a capability provider, v1 (#31492): `client.notify`.
//!
//! A world may ask a connected shell to run a client capability
//! (F13.7). The Android app offers one, `client.notify`: a re-sync hint
//! that carries no world text or content. It is off until the user
//! turns it on for the session, it answers only while the app is in
//! the foreground, and a hint never becomes a system notification, a
//! background wake or a push.
//!
//! - [`offer_frame`] builds the `provider_offer` the bridge sends after
//!   a join: `["client.notify"]` while the user allows it, `[]` to take
//!   the offer back.
//! - [`NotifyProvider::answer`] checks one host `provider_request` the
//!   way the native shell's `NotifyExecutor` does and returns the
//!   `provider_reply` to send, plus the hint when it was accepted.
//! - [`needs_resync`] says whether a hint is ahead of what the session
//!   has applied.

use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// The one provider the Android app offers.
pub const CLIENT_NOTIFY: &str = "client.notify";

/// Refusal: the user has not allowed hints in this session.
pub const REFUSAL_NOT_GRANTED: &str = "provider_not_granted";
/// Refusal: the user allowed hints, then turned them off.
pub const REFUSAL_REVOKED: &str = "provider_revoked";
/// Refusal: the host asked for a provider this app does not run.
pub const REFUSAL_UNAVAILABLE: &str = "provider_unavailable";
/// Refusal: more hints arrived in a minute than the local bound allows.
pub const REFUSAL_RATE_LIMITED: &str = "provider_rate_limited";
/// Refusal: the request's deadline had already passed.
pub const REFUSAL_EXPIRED: &str = "provider_timeout";
/// Refusal: the request had no nonce or no provider name.
pub const REFUSAL_MALFORMED: &str = "provider_malformed_request";
/// Refusal: a hint carried a `head` that is not an unsigned integer.
pub const REFUSAL_INVALID_HEAD: &str = "notify_invalid_head";
/// Refusal: a hint carried a content-bearing field. A hint is never a
/// data channel, so it is refused whole rather than shown.
pub const REFUSAL_CONTENT_FORBIDDEN: &str = "notify_content_forbidden";

/// Hints the app accepts per minute, the native shell's
/// `LocalBounds::NOTIFY_DEFAULT`.
pub const HINTS_PER_MINUTE: u32 = 30;

const RATE_WINDOW_MS: u64 = 60_000;

/// The `provider_offer` frame naming the providers the app runs now.
///
/// # Errors
///
/// When the shell contract rejects the frame.
pub fn offer_frame(allowed: bool) -> Result<Value> {
    offer_providers_frame(allowed, false)
}

/// The `provider_offer` frame for both providers the app can run:
/// `client.notify` while the user allows hints, and `client.file.read`
/// while a folder is picked for reads (#32203).
///
/// # Errors
///
/// When the shell contract rejects the frame.
pub fn offer_providers_frame(notify: bool, file_read: bool) -> Result<Value> {
    let mut providers: Vec<&str> = Vec::new();
    if notify {
        providers.push(CLIENT_NOTIFY);
    }
    if file_read {
        providers.push(crate::file_read::CLIENT_FILE_READ);
    }
    let frame = json!({"type": "provider_offer", "providers": providers});
    let kind = crate::check_client_frame(&frame)?;
    ensure!(
        kind == "provider_offer",
        "built a {kind} frame for an offer"
    );
    Ok(frame)
}

/// One accepted hint: the world sequence it names, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyHint {
    /// The world head the host says it has reached.
    pub head: Option<u64>,
}

/// The app's `client.notify` grant and its local rate bound.
#[derive(Clone, Debug, Default)]
pub struct NotifyProvider {
    granted: bool,
    revoked: bool,
    window_start_ms: u64,
    window_count: u32,
}

impl NotifyProvider {
    /// Allow or stop hints. Turning them off after allowing them makes
    /// later requests read as revoked, not as never granted.
    pub fn set_allowed(&mut self, allowed: bool) {
        if !allowed && self.granted {
            self.revoked = true;
        }
        if allowed {
            self.revoked = false;
        }
        self.granted = allowed;
    }

    /// Whether the user allows hints now.
    #[must_use]
    pub const fn allowed(&self) -> bool {
        self.granted
    }

    /// Answer one contract-checked `provider_request` at `now_ms`: the
    /// `provider_reply` to send, and the hint when it was accepted.
    pub fn answer(&mut self, request: &Value, now_ms: u64) -> (Value, Option<NotifyHint>) {
        let nonce = request["nonce"].as_str().unwrap_or_default();
        let provider = request["provider"].as_str().unwrap_or_default();
        let refuse = |code: &str| {
            (
                json!({"type": "provider_reply", "nonce": nonce, "ok": false, "error": code}),
                None,
            )
        };
        if nonce.is_empty() || provider.is_empty() {
            return refuse(REFUSAL_MALFORMED);
        }
        if request["deadline_ms"].as_u64().unwrap_or_default() == 0 {
            return refuse(REFUSAL_EXPIRED);
        }
        if provider != CLIENT_NOTIFY {
            return refuse(REFUSAL_UNAVAILABLE);
        }
        if !self.granted {
            return refuse(if self.revoked {
                REFUSAL_REVOKED
            } else {
                REFUSAL_NOT_GRANTED
            });
        }
        if now_ms.saturating_sub(self.window_start_ms) >= RATE_WINDOW_MS || self.window_count == 0 {
            self.window_start_ms = now_ms;
            self.window_count = 0;
        }
        if self.window_count >= HINTS_PER_MINUTE {
            return refuse(REFUSAL_RATE_LIMITED);
        }
        self.window_count += 1;
        match hint_head(&request["args"]) {
            Ok(head) => (
                json!({"type": "provider_reply", "nonce": nonce, "ok": true, "result_hex": ""}),
                Some(NotifyHint { head }),
            ),
            Err(code) => refuse(code),
        }
    }
}

/// The hint's `head`, checked as the native shell checks it.
fn hint_head(args: &Value) -> Result<Option<u64>, &'static str> {
    for forbidden in ["text", "content", "body", "data", "message"] {
        if args.get(forbidden).is_some_and(|value| !value.is_null()) {
            return Err(REFUSAL_CONTENT_FORBIDDEN);
        }
    }
    match args.get("head") {
        None => Ok(None),
        Some(value) if value.is_null() => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or(REFUSAL_INVALID_HEAD),
    }
}

/// Whether a hint asks for a re-sync: always with no local history or
/// a headless hint, otherwise exactly when the session is behind it
/// (the native shell's `notify_needs_resync`).
#[must_use]
pub const fn needs_resync(local: Option<u64>, hint: Option<u64>) -> bool {
    match (local, hint) {
        (None, _) | (_, None) => true,
        (Some(local), Some(hint)) => local < hint,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn request(provider: &str, args: Value) -> Value {
        json!({
            "type": "provider_request", "nonce": "ab12", "provider": provider,
            "args": args, "deadline_ms": 5000,
        })
    }

    #[test]
    fn the_offer_names_the_provider_only_while_allowed() {
        assert_eq!(
            offer_frame(true).unwrap(),
            json!({"type": "provider_offer", "providers": ["client.notify"]})
        );
        assert_eq!(
            offer_frame(false).unwrap(),
            json!({"type": "provider_offer", "providers": []})
        );
    }

    #[test]
    fn a_hint_is_refused_until_allowed_and_revoked_after() {
        let mut provider = NotifyProvider::default();
        let (reply, hint) = provider.answer(&request(CLIENT_NOTIFY, json!({})), 1);
        assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
        assert_eq!(hint, None);
        provider.set_allowed(true);
        let (reply, hint) = provider.answer(&request(CLIENT_NOTIFY, json!({"head": 7})), 2);
        assert_eq!(
            reply,
            json!({"type": "provider_reply", "nonce": "ab12", "ok": true, "result_hex": ""})
        );
        assert_eq!(hint, Some(NotifyHint { head: Some(7) }));
        crate::check_client_frame(&reply).unwrap();
        provider.set_allowed(false);
        let (reply, _) = provider.answer(&request(CLIENT_NOTIFY, json!({})), 3);
        assert_eq!(reply["error"], REFUSAL_REVOKED);
        crate::check_client_frame(&reply).unwrap();
    }

    #[test]
    fn content_bad_heads_other_providers_and_expired_requests_are_refused() {
        let mut provider = NotifyProvider::default();
        provider.set_allowed(true);
        for (frame, code) in [
            (
                request(CLIENT_NOTIFY, json!({"text": "hi"})),
                REFUSAL_CONTENT_FORBIDDEN,
            ),
            (
                request(CLIENT_NOTIFY, json!({"head": -1})),
                REFUSAL_INVALID_HEAD,
            ),
            (request("client.file.read", json!({})), REFUSAL_UNAVAILABLE),
            (
                json!({"type": "provider_request", "nonce": "ab12", "provider": CLIENT_NOTIFY,
                       "args": {}, "deadline_ms": 0}),
                REFUSAL_EXPIRED,
            ),
        ] {
            let (reply, hint) = provider.answer(&frame, 10);
            assert_eq!(reply["error"], code, "{frame}");
            assert_eq!(hint, None);
        }
    }

    #[test]
    fn hints_are_bounded_per_minute() {
        let mut provider = NotifyProvider::default();
        provider.set_allowed(true);
        for i in 0..HINTS_PER_MINUTE {
            let (reply, _) =
                provider.answer(&request(CLIENT_NOTIFY, json!({})), 1000 + u64::from(i));
            assert_eq!(reply["ok"], true);
        }
        let (reply, _) = provider.answer(&request(CLIENT_NOTIFY, json!({})), 2000);
        assert_eq!(reply["error"], REFUSAL_RATE_LIMITED);
        let (reply, _) = provider.answer(&request(CLIENT_NOTIFY, json!({})), 1000 + RATE_WINDOW_MS);
        assert_eq!(reply["ok"], true);
    }

    #[test]
    fn a_hint_asks_for_a_resync_only_when_ahead() {
        assert!(needs_resync(None, Some(1)));
        assert!(needs_resync(Some(5), None));
        assert!(needs_resync(Some(5), Some(6)));
        assert!(!needs_resync(Some(6), Some(6)));
    }
}
