//! Sharing a joined world with a friend from the Android shell (#32141).
//!
//! A joined session whose capability holds the `delegate` scope may mint a
//! narrower capability from its own with `attenuate`. The new capability
//! can do no more than the session's, expires no later, and is named for
//! the person it is for. The host answers with an `invite` frame carrying
//! it. The app hands that to the Android share sheet and keeps nothing.
//!
//! - [`share_frame`] builds the `attenuate` for one of three kinds of
//!   share, a friend's name and a lifetime in hours, checked against the
//!   embedded shell contract.
//! - [`shared_capability`] reads the host's `invite` reply.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

/// Longest friend's name the app sends, in characters.
pub const MAX_FRIEND_NAME_CHARS: usize = 64;

/// Longest lifetime the app offers for a shared capability, in hours.
pub const MAX_SHARE_HOURS: u64 = 168;

/// What a shared capability lets the friend do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareKind {
    /// Join and watch.
    Watch,
    /// Join and send input.
    Play,
    /// Join, send input and chat.
    PlayAndChat,
}

impl ShareKind {
    /// The kind for the app's code: 0 watch, 1 play, 2 play and chat.
    #[must_use]
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Watch),
            1 => Some(Self::Play),
            2 => Some(Self::PlayAndChat),
            _ => None,
        }
    }

    /// The scope names the `attenuate` frame asks for.
    #[must_use]
    pub const fn scopes(self) -> &'static [&'static str] {
        match self {
            Self::Watch => &["join"],
            Self::Play => &["join", "input"],
            Self::PlayAndChat => &["join", "chat", "input"],
        }
    }
}

/// The `attenuate` frame that shares the world: `kind`'s scopes, named
/// `name`, expiring `hours` after `now_ms` (Unix milliseconds).
///
/// # Errors
///
/// When the name is empty, not one line or too long, the lifetime is
/// outside 1 to [`MAX_SHARE_HOURS`] hours, or the shell contract rejects
/// the frame.
pub fn share_frame(kind: ShareKind, name: &str, hours: u64, now_ms: u64) -> Result<Value> {
    let name = name.trim();
    ensure!(!name.is_empty(), "name the friend you are sharing with");
    ensure!(
        name.chars().count() <= MAX_FRIEND_NAME_CHARS && !name.chars().any(char::is_control),
        "a friend's name is one line of at most {MAX_FRIEND_NAME_CHARS} characters"
    );
    ensure!(
        (1..=MAX_SHARE_HOURS).contains(&hours),
        "a share lasts 1 to {MAX_SHARE_HOURS} hours"
    );
    let expires_at = now_ms
        .checked_add(hours * 3_600_000)
        .context("share expiry overflows")?;
    let frame = json!({
        "type": "attenuate",
        "name": name,
        "scopes": kind.scopes(),
        "expires_at": expires_at,
    });
    let kind = crate::check_client_frame(&frame)?;
    ensure!(kind == "attenuate", "built a {kind} frame for a share");
    Ok(frame)
}

/// A capability the host minted for a friend, as the app shares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SharedCapability {
    /// The new capability: a secret, handed to the share sheet only.
    pub capability: String,
    /// The name the friend joins under.
    pub display_name: String,
}

/// Read the host's `invite` reply to a share.
///
/// # Errors
///
/// When the frame is not an `invite` with a capability and a name.
pub fn shared_capability(frame: &Value) -> Result<SharedCapability> {
    ensure!(
        frame.get("type").and_then(Value::as_str) == Some("invite"),
        "not an invite reply"
    );
    Ok(SharedCapability {
        capability: frame
            .get("capability")
            .and_then(Value::as_str)
            .filter(|capability| !capability.is_empty())
            .context("the invite has no capability")?
            .to_owned(),
        display_name: frame
            .get("display_name")
            .and_then(Value::as_str)
            .context("the invite has no name")?
            .to_owned(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_share_asks_for_the_kinds_scopes_until_its_expiry() {
        let frame = share_frame(ShareKind::Play, " Ada ", 24, 1_000).unwrap();
        assert_eq!(
            frame,
            json!({
                "type": "attenuate", "name": "Ada", "scopes": ["join", "input"],
                "expires_at": 1_000 + 24 * 3_600_000,
            })
        );
        assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
        assert_eq!(ShareKind::Watch.scopes(), ["join"]);
        assert_eq!(ShareKind::PlayAndChat.scopes(), ["join", "chat", "input"]);
        assert_eq!(ShareKind::from_code(3), None);
    }

    #[test]
    fn a_share_without_a_name_or_a_sane_lifetime_stays_on_the_phone() {
        assert!(share_frame(ShareKind::Watch, " ", 24, 0).is_err());
        assert!(share_frame(ShareKind::Watch, "a\nb", 24, 0).is_err());
        assert!(share_frame(ShareKind::Watch, &"x".repeat(65), 24, 0).is_err());
        assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
        assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    }

    #[test]
    fn an_invite_reply_reads_as_the_shared_capability() {
        let frame = json!({"type": "invite", "capability": "cap", "participant_id": 3, "display_name": "Ada"});
        assert_eq!(
            shared_capability(&frame).unwrap(),
            SharedCapability {
                capability: "cap".to_owned(),
                display_name: "Ada".to_owned(),
            }
        );
        assert!(shared_capability(&json!({"type": "invite", "capability": ""})).is_err());
    }
}
