//! Cross-app threads over the signed chat log. The v1 marker and strict JSON
//! distinguish the new vocabulary without changing chat.message.v1. Existing
//! clients can still display the text and follow its event and blob links.
//! Targets are names, never instructions to fetch a URL or disclose an object.

use std::collections::HashMap;

use id_core::id_shape::{HashProfile, Id};
use id_core::text::sanitize_chat;
use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind, ChatMessage, ChatRecord};
use p2panda_core::Hash;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use super::LocalEvents;

mod graph;

const PREFIX: &str = "id.discussion.v1 ";

/// Input to a group discussion. Event IDs are local to the chosen group's
/// visible history. The author is taken from the signature, never this input.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscussionDraft {
    /// An HTTP(S) URL, opaque id: URI, or raw BLAKE3 content ID.
    pub target: String,
    /// Body text. The complete encoded post must fit the signed chat limit.
    pub text: String,
    /// Optional lowercase category slug of at most 32 ASCII characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// A visible discussion event on this very target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<Hash>,
    /// A visible discussion event, including on another target in this group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<Hash>,
    /// Content ID of the author's image. A reference only, not a read grant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// A verified discussion post and its graph identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscussionPost {
    /// Signed chat event ID, also used when replying or quoting.
    pub id: Hash,
    /// The key that signed the event.
    pub author: AuthorKey,
    /// Normalized fields retrieved from the signed event.
    pub draft: DiscussionDraft,
}

/// Shared refusal vocabulary for native and HTTP callers.
#[derive(Debug, thiserror::Error)]
pub enum DiscussionError {
    /// A local draft or filter is malformed.
    #[error("invalid discussion {0}")]
    Invalid(&'static str),
    /// Same refusal for an unknown group and a group the node cannot read.
    #[error("group unavailable to this node")]
    Forbidden,
    /// No distinction between hidden, missing or wrong-target references.
    #[error("discussion reference unavailable")]
    Reference,
    /// Read, signing or admission failure.
    #[error(transparent)]
    Store(#[from] anyhow::Error),
}

fn blob_id(value: &str) -> Option<Hash> {
    match Id::parse_text(value).ok()? {
        Id::Content(id) if id.profile() == HashProfile::RawBlake3_256 => {
            Some(Hash::from_bytes(*id.digest()))
        }
        _ => None,
    }
}

/// Normalize the target once for both publishing and matching. Keep path,
/// query and fragment, including selection anchors. Never dereference a URL.
pub fn discussion_target(raw: &str) -> Result<String, DiscussionError> {
    let invalid = DiscussionError::Invalid("target");
    if raw.len() > 1024 || raw.chars().any(char::is_whitespace) || sanitize_chat(raw) != raw {
        return Err(invalid);
    }
    if blob_id(raw).is_some() {
        return Ok(raw.to_owned());
    }
    let url = Url::parse(raw).map_err(|_| DiscussionError::Invalid("target"))?;
    if !url.username().is_empty() || url.password().is_some() || url.as_str().len() > 1024 {
        return Err(invalid);
    }
    match url.scheme() {
        "http" | "https"
            if url.has_host()
                && raw
                    .get(url.scheme().len()..)
                    .is_some_and(|tail| tail.starts_with("://")) =>
        {
            Ok(url.into())
        }
        "id" if url.cannot_be_a_base() && !url.path().is_empty() => Ok(url.into()),
        _ => Err(invalid),
    }
}

fn category_ok(category: &str) -> bool {
    (1..=32).contains(&category.len())
        && category.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || (i > 0 && matches!(b, b'-' | b'_'))
        })
}

impl DiscussionDraft {
    fn normalize(&mut self) -> Result<(), DiscussionError> {
        self.target = discussion_target(&self.target)?;
        self.text = sanitize_chat(&self.text).nfc().collect();
        if self.text.is_empty() {
            return Err(DiscussionError::Invalid("text"));
        }
        if self.category.as_deref().is_some_and(|s| !category_ok(s)) {
            return Err(DiscussionError::Invalid("category"));
        }
        Ok(())
    }

    fn message<'a>(
        &self,
        author: AuthorKey,
        prior: impl Fn(Hash) -> Option<&'a DiscussionPost>,
    ) -> Result<ChatMessage, DiscussionError> {
        let mut links = Vec::new();
        for event in [self.reply_to, self.quote].into_iter().flatten() {
            let post = prior(event).ok_or(DiscussionError::Reference)?;
            if self.reply_to == Some(event) && post.draft.target != self.target {
                return Err(DiscussionError::Reference);
            }
            let link = ChatLink {
                kind: ChatLinkKind::Event,
                hash: event,
                author: post.author,
                hint: None,
            };
            if !links.contains(&link) {
                links.push(link);
            }
        }
        if let Some(image) = &self.image {
            links.push(ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_id(image).ok_or(DiscussionError::Invalid("image"))?,
                author,
                hint: None,
            });
        }
        let json = serde_json::to_string(self).map_err(|_| DiscussionError::Invalid("body"))?;
        ChatMessage::new(&format!("{PREFIX}{json}"), links)
            .map_err(|_| DiscussionError::Invalid("body (2048-byte encoded limit)"))
    }
}

// Recompute the signed links on receipt too. References can name only
// earlier valid entries in this policy-cut timeline. No recursive expansion,
// no global event lookup, and no dependence on arrival order.
fn project(records: Vec<ChatRecord>) -> Vec<DiscussionPost> {
    let mut posts = Vec::new();
    let mut index: HashMap<Hash, usize> = HashMap::new();
    for record in records {
        let Some(raw) = record.message.text.strip_prefix(PREFIX) else {
            continue;
        };
        let Ok(mut draft) = serde_json::from_str::<DiscussionDraft>(raw) else {
            continue;
        };
        let prior = |id| index.get(&id).and_then(|&i| posts.get(i));
        if draft.normalize().is_err()
            || draft.message(record.author, prior).as_ref().ok() != Some(&record.message)
        {
            continue;
        }
        index.insert(record.id, posts.len());
        posts.push(DiscussionPost {
            id: record.id,
            author: record.author,
            draft,
        });
    }
    posts
}

impl LocalEvents {
    /// The group's valid linked discussions in causal order, with the same
    /// roster and history rules as ordinary chat.
    pub fn discussions(&self, group: Hash) -> Result<Vec<DiscussionPost>, DiscussionError> {
        if !self.is_member(group)? {
            return Err(DiscussionError::Forbidden);
        }
        Ok(project(self.chat_timeline(group)?))
    }

    /// Publish a signed discussion to the group via the existing rate-limited
    /// chat writer and range-sync log. Never copy text out of a quoted post.
    pub fn send_discussion(
        &mut self,
        group: Hash,
        mut draft: DiscussionDraft,
    ) -> Result<DiscussionPost, DiscussionError> {
        draft.normalize()?;
        let author = self.author();
        let referenced = draft.reply_to.is_some() || draft.quote.is_some();
        let history = if referenced {
            self.discussions(group)?
        } else {
            if !self.is_member(group)? {
                return Err(DiscussionError::Forbidden);
            }
            Vec::new()
        };
        let message = draft.message(author, |id| history.iter().find(|post| post.id == id))?;
        // Reserve the cited authors' current heads when the frontier overflows.
        // Otherwise a valid citation could sort before its source on a peer.
        let required = if referenced {
            self.frontier()?
                .into_iter()
                .filter(|head| {
                    message
                        .links
                        .iter()
                        .any(|link| link.kind == ChatLinkKind::Event && link.author == head.author)
                })
                .map(|head| head.event)
                .collect()
        } else {
            Vec::new()
        };
        let id = self.send_chat_after(group, message, &required)?;
        Ok(DiscussionPost { id, author, draft })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_discussion_targets_and_slugs() {
        // Oracle: only safe address forms and credential-free URLs are names.
        for invalid in [
            "file:///etc",
            "javascript:alert(1)",
            "https://user:pass@example.org",
            "https://a\nb",
            "id:",
            "id://name/path",
            "content/raw-blake3-256.deadbeef",
        ] {
            assert!(discussion_target(invalid).is_err(), "{invalid}");
        }
        for invalid in ["", "-start", "Space", "two words", "apps/forum"] {
            assert!(!category_ok(invalid));
        }
        assert!(category_ok("a-z_3"));
        assert!(!category_ok(&"a".repeat(33)));
        let content = format!("content/raw-blake3-256.{}", "ab".repeat(32));
        assert_eq!(discussion_target(&content).unwrap(), content);
        assert!(discussion_target(&format!("id:{}", "a".repeat(1022))).is_err());
    }

    proptest! {
        // Oracle: all clients reopening a saved target get its same identity.
        #[test]
        fn test_discussion_target_idempotence(path in "[a-z0-9_-]{1,60}") {
            for name in [format!("https://HOST.example:443/{path}?p=1#section"), format!("id:app/{path}")] {
                let once = discussion_target(&name).unwrap();
                prop_assert_eq!(discussion_target(&once).unwrap(), once);
            }
        }
    }
}
