//! Abuse terms as a typed, validated record (#18853, IDEA-0510; the
//! first slice named by the scoping verdict on that issue).
//!
//! A world's abuse posture was a compiled-in constant in `id-worlds`
//! (the chat caps), invisible to anything that inspects capabilities.
//! This module makes the terms a value: [`AbuseTerms`] carries the
//! rate term for world chat, validates it, and turns it into the
//! shared #2244 abuse evaluator's [`AbusePolicy`]. The world runtime
//! seeds its chat evaluator from [`AbuseTerms::default`], whose rate
//! is exactly the historical cap, so behaviour is unchanged.
//!
//! Three things are deliberately not here yet, each a later slice:
//!
//! - **The carrier.** Whether the terms ride on the world manifest or
//!   on each capability grant is an open decision on #18853. The
//!   record is shaped to fit either: it is a plain serde value with
//!   no reference to the artefact that holds it.
//! - **Audience and admission cost.** The issue's other two terms
//!   have no consumer in the runtime today, so they are not modelled
//!   until one exists.
//! - **Journaled refusals and report/block records.** A refusal is
//!   still answered by the session driver and never reaches the
//!   journal; recording it needs a journal-version bump under the
//!   #227 contract.

use anyhow::{Result, ensure};
use id_core::abuse::{AbusePolicy, BucketLimits};
use serde::{Deserialize, Serialize};

/// Historical world-chat burst: lines a participant may send at once.
pub const DEFAULT_CHAT_BURST: u32 = 50;

/// Historical world-chat window, in seconds, over which the burst
/// refills.
pub const DEFAULT_CHAT_WINDOW_SECS: u32 = 10;

/// Largest burst a rate term may declare. A bound, not a target: it
/// keeps a mistyped term from disabling the limit in effect.
pub const MAX_BURST: u32 = 10_000;

/// Longest refill window a rate term may declare (one hour).
pub const MAX_WINDOW_SECS: u32 = 3_600;

/// One rate term: a token bucket of `burst` units that refills over
/// `window_secs` seconds, applied per participant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateTerms {
    /// Units a participant may spend at once.
    pub burst: u32,
    /// Seconds over which a spent burst refills.
    pub window_secs: u32,
}

impl RateTerms {
    /// A rate term. Call [`RateTerms::validate`] before relying on it.
    #[must_use]
    pub const fn new(burst: u32, window_secs: u32) -> Self {
        Self { burst, window_secs }
    }

    /// The historical world-chat cap: 50 lines per 10 seconds.
    #[must_use]
    pub const fn default_chat() -> Self {
        Self::new(DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS)
    }

    /// Check the term is enforceable as declared.
    ///
    /// The evaluator refills in whole units per second, so a burst
    /// smaller than its window would refill at zero per second and
    /// never recover; that is refused rather than silently rounded.
    ///
    /// # Errors
    ///
    /// Returns an error when the burst or window is zero or above its
    /// bound, or when the burst is smaller than the window.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.burst >= 1, "rate burst must be at least 1");
        ensure!(
            self.window_secs >= 1,
            "rate window must be at least 1 second"
        );
        ensure!(
            self.burst <= MAX_BURST,
            "rate burst {} exceeds the bound {MAX_BURST}",
            self.burst
        );
        ensure!(
            self.window_secs <= MAX_WINDOW_SECS,
            "rate window {}s exceeds the bound {MAX_WINDOW_SECS}s",
            self.window_secs
        );
        ensure!(
            self.burst >= self.window_secs,
            "rate burst {} is smaller than its window {}s, so it would never refill",
            self.burst,
            self.window_secs
        );
        Ok(())
    }

    /// The evaluator bucket for this term: the same burst, and the
    /// sustained rate the burst over the window gives, in whole units
    /// per second. Byte limits stay off (zero), as they were for chat.
    #[must_use]
    pub fn bucket_limits(&self) -> BucketLimits {
        BucketLimits {
            frames_per_sec: u64::from(self.burst) / u64::from(self.window_secs.max(1)),
            frame_burst: u64::from(self.burst),
            bytes_per_sec: 0,
            byte_burst: 0,
        }
    }
}

/// The abuse terms of a world, as a record. Today it holds the chat
/// rate term only (see the module docs for what follows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbuseTerms {
    /// Per-participant rate for world chat lines.
    #[serde(default = "RateTerms::default_chat")]
    pub chat: RateTerms,
}

impl Default for AbuseTerms {
    fn default() -> Self {
        Self {
            chat: RateTerms::default_chat(),
        }
    }
}

impl AbuseTerms {
    /// Check every term is enforceable as declared.
    ///
    /// # Errors
    ///
    /// Returns the first invalid term's error, prefixed with its name.
    pub fn validate(&self) -> Result<()> {
        self.chat
            .validate()
            .map_err(|error| error.context("chat rate term"))
    }

    /// The abuse-evaluator policy for world chat. One bucket per
    /// participant, the same before and after authorization, and no
    /// connection cap: chat is admitted per participant, not per peer.
    #[must_use]
    pub fn chat_policy(&self) -> AbusePolicy {
        let limits = self.chat.bucket_limits();
        AbusePolicy {
            authorized: limits,
            pre_authorization: limits,
            max_connections_per_peer: usize::MAX,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn default_terms_are_the_historical_chat_cap() {
        let terms = AbuseTerms::default();
        assert_eq!(terms.chat, RateTerms::new(50, 10));
        terms.validate().unwrap();
        let policy = terms.chat_policy();
        let want = BucketLimits {
            frames_per_sec: 5,
            frame_burst: 50,
            bytes_per_sec: 0,
            byte_burst: 0,
        };
        assert_eq!(policy.authorized, want);
        assert_eq!(policy.pre_authorization, want);
        assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    #[test]
    fn validate_refuses_unenforceable_terms() {
        for (burst, window, needle) in [
            (0, 10, "at least 1"),
            (50, 0, "at least 1 second"),
            (MAX_BURST + 1, 10, "exceeds the bound"),
            (MAX_BURST, MAX_WINDOW_SECS + 1, "exceeds the bound"),
            (5, 10, "never refill"),
        ] {
            let error = RateTerms::new(burst, window).validate().unwrap_err();
            assert!(
                error.to_string().contains(needle),
                "{burst}/{window}: {error}"
            );
        }
        RateTerms::new(10, 10).validate().unwrap();
        RateTerms::new(MAX_BURST, MAX_WINDOW_SECS)
            .validate()
            .unwrap();
        let error = AbuseTerms {
            chat: RateTerms::new(5, 10),
        }
        .validate()
        .unwrap_err();
        assert!(
            format!("{error:#}").starts_with("chat rate term"),
            "{error:#}"
        );
    }

    #[test]
    fn terms_round_trip_and_default_when_absent() {
        let terms = AbuseTerms {
            chat: RateTerms::new(120, 60),
        };
        let json = serde_json::to_string(&terms).unwrap();
        assert_eq!(json, r#"{"chat":{"burst":120,"window_secs":60}}"#);
        assert_eq!(serde_json::from_str::<AbuseTerms>(&json).unwrap(), terms);
        assert_eq!(
            serde_json::from_str::<AbuseTerms>("{}").unwrap(),
            AbuseTerms::default()
        );
        assert!(serde_json::from_str::<AbuseTerms>(r#"{"chat":{"burst":1}}"#).is_err());
        assert!(serde_json::from_str::<AbuseTerms>(r#"{"audience":"all"}"#).is_err());
        let toml_text = toml::to_string(&terms).unwrap();
        assert_eq!(toml::from_str::<AbuseTerms>(&toml_text).unwrap(), terms);
    }
}
