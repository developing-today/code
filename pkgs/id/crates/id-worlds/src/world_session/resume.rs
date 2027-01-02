//! Resume tokens and a bounded screen-baseline cache (F12.11 phase 2).
//!
//! A resume token names the exact view revision a client applied. The token is
//! an opaque cache key, never an authorization credential: a reconnect still
//! has to join with a valid capability, and a baseline is honored only for the
//! participant, screen version and dimensions that produced it. Anything else
//! falls back to a full view, which is always correct.
//!
//! The cache is bounded in both size ([`MAX_RESUME_BASELINES`]) and age
//! ([`RESUME_BASELINE_TTL`]); eviction is least-recently-issued first, matching
//! the design's "bounded baseline with predictable fallback" recommendation
//! (`doc/2026-11-01_design_id805.md` §2.4).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::world_presentation::ScreenSurface;

/// Most retained screen baselines per world service.
pub(crate) const MAX_RESUME_BASELINES: usize = 64;
/// How long a retained baseline may be resumed from.
pub(crate) const RESUME_BASELINE_TTL: Duration = Duration::from_secs(600);
/// Entropy in one resume token, before hex encoding.
const RESUME_TOKEN_SEED_BYTES: usize = 16;

/// One retained screen a client may resume from.
#[derive(Clone, Debug)]
pub(crate) struct ScreenBaseline {
    /// The participant whose joined session applied this screen.
    pub(crate) participant: u64,
    /// The view revision the client holds.
    pub(crate) revision: u64,
    /// Screen format version; a patch never crosses versions.
    pub(crate) version: u8,
    /// Screen columns; a patch never crosses viewports.
    pub(crate) width: u16,
    /// Screen rows; a patch never crosses viewports.
    pub(crate) height: u16,
    /// The applied screen, retained so the catch-up patch can be diffed.
    pub(crate) screen: ScreenSurface,
    issued: Instant,
}

impl ScreenBaseline {
    /// A baseline for the screen revision `revision`, stamped at issuance.
    pub(crate) fn new(
        participant: u64,
        revision: u64,
        version: u8,
        width: u16,
        height: u16,
        screen: ScreenSurface,
    ) -> Self {
        Self {
            participant,
            revision,
            version,
            width,
            height,
            screen,
            issued: Instant::now(),
        }
    }
}

/// Bounded least-recently-issued cache of screen baselines.
#[derive(Debug)]
pub(crate) struct BaselineCache {
    capacity: usize,
    ttl: Duration,
    /// Monotonic seed: guarantees a fresh token per issuance.
    next_token: u64,
    /// Oldest entry first.
    entries: VecDeque<(String, ScreenBaseline)>,
}

impl Default for BaselineCache {
    fn default() -> Self {
        Self::new(MAX_RESUME_BASELINES, RESUME_BASELINE_TTL)
    }
}

impl BaselineCache {
    pub(crate) const fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            capacity,
            ttl,
            next_token: 0,
            entries: VecDeque::new(),
        }
    }

    /// Retain `baseline` and return the opaque token that names it.
    pub(crate) fn issue(&mut self, baseline: ScreenBaseline) -> String {
        self.evict_expired();
        while self.entries.len() >= self.capacity.max(1) {
            let _ = self.entries.pop_front();
        }
        let token = self.next_token();
        self.entries.push_back((
            token.clone(),
            ScreenBaseline {
                issued: Instant::now(),
                ..baseline
            },
        ));
        token
    }

    /// Take the baseline `token` names, when it still belongs to `participant`
    /// and matches the screen shape the caller is about to send.
    ///
    /// A token that is unknown or expired is a miss. A token bound to another
    /// participant (or shape) is also reported as a miss, but the baseline is
    /// NOT consumed: it stays cached for its own context. Either way the
    /// caller falls back to a full view for this presentation.
    pub(crate) fn take_matching(
        &mut self,
        token: &str,
        participant: u64,
        version: u8,
        width: u16,
        height: u16,
    ) -> Option<ScreenBaseline> {
        self.evict_expired();
        let position = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == token)?;
        {
            let Some((_, baseline)) = self.entries.get(position) else {
                return None;
            };
            if baseline.participant != participant
                || baseline.version != version
                || baseline.width != width
                || baseline.height != height
            {
                // A miss never consumes the baseline: the token may still be
                // presented again in its own context (PR #5036 invariant).
                return None;
            }
        }
        let (_, baseline) = self.entries.remove(position)?;
        Some(baseline)
    }

    /// Peek the viewport bound to a live token without consuming its baseline.
    ///
    /// Reconnected sessions need this before their first view is rendered;
    /// `take_matching` still performs the one-shot, shape-checked consume.
    pub(crate) fn viewport_for(&mut self, token: &str, participant: u64) -> Option<(u16, u16)> {
        self.evict_expired();
        let (_, baseline) = self
            .entries
            .iter()
            .find(|(candidate, _)| candidate == token)?;
        (baseline.participant == participant).then_some((baseline.width, baseline.height))
    }

    fn next_token(&mut self) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"developing-today/id-world-resume-token/v1\0");
        hasher.update(&self.next_token.to_be_bytes());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        hasher.update(&now.as_nanos().to_be_bytes());
        self.next_token = self.next_token.wrapping_add(1);
        let digest = hasher.finalize();
        digest.as_bytes().iter().take(RESUME_TOKEN_SEED_BYTES).fold(
            String::with_capacity(RESUME_TOKEN_SEED_BYTES * 2),
            |mut hex, byte| {
                use std::fmt::Write as _;
                let _ = write!(hex, "{byte:02x}");
                hex
            },
        )
    }

    fn evict_expired(&mut self) {
        let now = Instant::now();
        let ttl = self.ttl;
        self.entries
            .retain(|(_, baseline)| now.saturating_duration_since(baseline.issued) < ttl);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_presentation::{ScreenCell, ScreenSurface};
    use proptest::prelude::*;

    fn screen(glyph: &str) -> ScreenSurface {
        ScreenSurface::from_cells(
            1,
            1,
            vec![ScreenCell {
                symbol: glyph.to_owned(),
                fg: 0,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: None,
            }],
        )
        .expect("a 1x1 screen")
    }

    fn baseline(participant: u64, revision: u64) -> ScreenBaseline {
        ScreenBaseline::new(participant, revision, 1, 1, 1, screen("a"))
    }

    fn screen_2x1() -> ScreenSurface {
        let cell = |glyph: &str| ScreenCell {
            symbol: glyph.to_owned(),
            fg: 0,
            bg: 0,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
            columns: 1,
            token: None,
        };
        ScreenSurface::from_cells(2, 1, vec![cell("a"), cell("b")]).expect("a 2x1 screen")
    }

    #[test]
    fn a_token_names_one_bound_baseline_and_is_consumed() {
        let mut cache = BaselineCache::default();
        let token = cache.issue(baseline(7, 3));
        assert!(
            cache.take_matching(&token, 8, 1, 1, 1).is_none(),
            "another participant misses"
        );
        let again = cache.issue(baseline(7, 4));
        assert!(
            cache.take_matching(&again, 7, 1, 2, 1).is_none(),
            "another viewport misses"
        );
        let third = cache.issue(baseline(7, 5));
        assert!(
            cache.take_matching(&third, 7, 2, 1, 1).is_none(),
            "another version misses"
        );
        let fourth = cache.issue(baseline(7, 6));
        let taken = cache
            .take_matching(&fourth, 7, 1, 1, 1)
            .expect("a matching token resumes");
        assert_eq!(taken.revision, 6);
        assert!(
            cache.take_matching(&fourth, 7, 1, 1, 1).is_none(),
            "a token is single-use"
        );
    }

    #[test]
    fn a_mismatched_presentation_does_not_consume_the_baseline() {
        let mut cache = BaselineCache::default();
        let token = cache.issue(baseline(7, 3));
        assert!(
            cache.take_matching(&token, 8, 1, 1, 1).is_none(),
            "another participant misses"
        );
        assert!(
            cache.take_matching(&token, 7, 1, 2, 1).is_none(),
            "another viewport misses"
        );
        assert!(
            cache.take_matching(&token, 7, 2, 1, 1).is_none(),
            "another version misses"
        );
        let taken = cache
            .take_matching(&token, 7, 1, 1, 1)
            .expect("the baseline survives mismatched presentations");
        assert_eq!(taken.revision, 3);
        assert!(
            cache.take_matching(&token, 7, 1, 1, 1).is_none(),
            "a matched token is still single-use"
        );
    }

    #[test]
    fn viewport_for_peeks_without_consuming() {
        let mut cache = BaselineCache::default();
        let token = cache.issue(ScreenBaseline::new(7, 3, 1, 2, 1, screen_2x1()));
        assert_eq!(
            cache.viewport_for(&token, 8),
            None,
            "another participant peeks nothing"
        );
        assert_eq!(
            cache.viewport_for("not-a-token", 7),
            None,
            "an unknown token peeks nothing"
        );
        assert_eq!(
            cache.viewport_for(&token, 7),
            Some((2, 1)),
            "the bound viewport peeks"
        );
        let taken = cache
            .take_matching(&token, 7, 1, 2, 1)
            .expect("the peek left the baseline in place");
        assert_eq!(taken.revision, 3);
        assert_eq!(
            cache.viewport_for(&token, 7),
            None,
            "a consumed token peeks nothing"
        );
    }

    #[test]
    fn tampered_tokens_are_misses() {
        let mut cache = BaselineCache::default();
        let token = cache.issue(baseline(1, 0));
        let mut tampered = token.clone();
        tampered.replace_range(0..1, if token.starts_with('0') { "1" } else { "0" });
        assert!(cache.take_matching(&tampered, 1, 1, 1, 1).is_none());
        assert!(cache.take_matching("not-a-token", 1, 1, 1, 1).is_none());
        assert_eq!(
            cache.entries.len(),
            1,
            "a miss does not consume another token"
        );
    }

    #[test]
    fn the_cache_is_bounded_in_age_and_size() {
        let mut expired = BaselineCache::new(8, Duration::ZERO);
        let token = expired.issue(baseline(1, 0));
        assert!(
            expired.take_matching(&token, 1, 1, 1, 1).is_none(),
            "expired baselines miss"
        );

        let mut small = BaselineCache::new(1, RESUME_BASELINE_TTL);
        let first = small.issue(baseline(1, 0));
        let second = small.issue(baseline(1, 1));
        assert!(
            small.take_matching(&first, 1, 1, 1, 1).is_none(),
            "the oldest entry is evicted"
        );
        assert!(small.take_matching(&second, 1, 1, 1, 1).is_some());
    }

    #[test]
    fn tokens_are_unique() {
        let mut cache = BaselineCache::default();
        let tokens: std::collections::BTreeSet<String> = (0..64)
            .map(|revision| cache.issue(baseline(1, revision)))
            .collect();
        assert_eq!(tokens.len(), 64);
    }

    proptest! {
        #[test]
        fn cache_never_exceeds_effective_capacity(
            capacity in 0usize..=16,
            issue_count in 1usize..=48,
        ) {
            let effective_cap = capacity.max(1);
            let mut cache = BaselineCache::new(capacity, RESUME_BASELINE_TTL);
            let mut issued = Vec::with_capacity(issue_count);
            for rev in 0..issue_count {
                let token = cache.issue(baseline(1, rev as u64));
                prop_assert!(cache.entries.len() <= effective_cap);
                issued.push((rev as u64, token));
            }
            let evicted_count = issue_count.saturating_sub(effective_cap);
            for (_, token) in &issued[..evicted_count] {
                prop_assert!(cache.take_matching(token, 1, 1, 1, 1).is_none());
            }
            for (rev, token) in &issued[evicted_count..] {
                let taken = cache.take_matching(token, 1, 1, 1, 1);
                prop_assert!(taken.is_some());
                if let Some(found) = taken {
                    prop_assert_eq!(found.revision, *rev);
                }
            }
            prop_assert!(cache.entries.is_empty());
        }

        #[test]
        fn mismatched_lookup_never_consumes_and_exact_match_is_single_use(
            participant in any::<u64>(),
            revision in any::<u64>(),
            version in any::<u8>(),
            width in 1u16..=400,
            height in 1u16..=200,
            mismatch_mask in 1u8..=15,
        ) {
            let mut cache = BaselineCache::default();
            let token = cache.issue(ScreenBaseline::new(
                participant,
                revision,
                version,
                width,
                height,
                screen("a"),
            ));

            let bad_participant = if mismatch_mask & 1 != 0 {
                participant.wrapping_add(1)
            } else {
                participant
            };
            let bad_version = if mismatch_mask & 2 != 0 {
                version.wrapping_add(1)
            } else {
                version
            };
            let bad_width = if mismatch_mask & 4 != 0 {
                width.wrapping_add(1)
            } else {
                width
            };
            let bad_height = if mismatch_mask & 8 != 0 {
                height.wrapping_add(1)
            } else {
                height
            };

            prop_assert!(cache
                .take_matching(&token, bad_participant, bad_version, bad_width, bad_height)
                .is_none());
            prop_assert_eq!(cache.viewport_for(&token, participant.wrapping_add(1)), None);
            prop_assert_eq!(cache.viewport_for(&token, participant), Some((width, height)));

            let taken = cache.take_matching(&token, participant, version, width, height);
            prop_assert!(taken.is_some());
            if let Some(found) = taken {
                prop_assert_eq!(found.participant, participant);
                prop_assert_eq!(found.revision, revision);
                prop_assert_eq!(found.version, version);
                prop_assert_eq!(found.width, width);
                prop_assert_eq!(found.height, height);
            }
            prop_assert!(cache
                .take_matching(&token, participant, version, width, height)
                .is_none());
            prop_assert_eq!(cache.viewport_for(&token, participant), None);
        }

        #[test]
        fn issued_tokens_are_fixed_width_lowercase_hex_and_unique(
            count in 1usize..=32,
        ) {
            let mut cache = BaselineCache::new(64, RESUME_BASELINE_TTL);
            let mut seen = std::collections::BTreeSet::new();
            for rev in 0..count {
                let token = cache.issue(baseline(1, rev as u64));
                prop_assert_eq!(token.len(), RESUME_TOKEN_SEED_BYTES * 2);
                prop_assert!(token
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
                prop_assert!(seen.insert(token));
            }
        }

        #[test]
        fn zero_ttl_cache_never_serves_issued_tokens(
            participant in any::<u64>(),
            revision in any::<u64>(),
            version in any::<u8>(),
            width in 1u16..=400,
            height in 1u16..=200,
        ) {
            let mut cache = BaselineCache::new(4, Duration::ZERO);
            let token = cache.issue(ScreenBaseline::new(
                participant,
                revision,
                version,
                width,
                height,
                screen("a"),
            ));
            prop_assert_eq!(cache.viewport_for(&token, participant), None);
            prop_assert!(cache
                .take_matching(&token, participant, version, width, height)
                .is_none());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;
    use crate::world_presentation::{ScreenCell, ScreenSurface};

    fn test_screen() -> ScreenSurface {
        ScreenSurface::from_cells(
            1,
            1,
            vec![ScreenCell {
                symbol: "a".to_owned(),
                fg: 0,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: None,
            }],
        )
        .expect("a 1x1 screen")
    }

    proptest! {
        #[test]
        fn prop_issued_tokens_are_32_lowercase_hex_and_unique(
            revisions in prop::collection::vec(any::<u64>(), 1..=32),
            participant in any::<u64>(),
        ) {
            let mut cache = BaselineCache::new(64, RESUME_BASELINE_TTL);
            let mut seen = BTreeSet::new();
            for rev in revisions {
                let token = cache.issue(ScreenBaseline::new(
                    participant,
                    rev,
                    1,
                    80,
                    24,
                    test_screen(),
                ));
                prop_assert_eq!(token.len(), RESUME_TOKEN_SEED_BYTES * 2);
                prop_assert!(token.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
                prop_assert!(seen.insert(token));
            }
        }

        #[test]
        fn prop_take_matching_enforces_exact_binding_without_consuming_on_mismatch(
            participant in 0u64..1000,
            other_participant in 0u64..1000,
            revision in any::<u64>(),
            version in 0u8..8,
            other_version in 0u8..8,
            width in 1u16..200,
            other_width in 1u16..200,
            height in 1u16..100,
            other_height in 1u16..100,
        ) {
            let mut cache = BaselineCache::default();
            let token = cache.issue(ScreenBaseline::new(
                participant,
                revision,
                version,
                width,
                height,
                test_screen(),
            ));

            if other_participant != participant {
                prop_assert_eq!(cache.viewport_for(&token, other_participant), None);
                prop_assert!(cache.take_matching(&token, other_participant, version, width, height).is_none());
            }
            if other_version != version {
                prop_assert!(cache.take_matching(&token, participant, other_version, width, height).is_none());
            }
            if other_width != width || other_height != height {
                prop_assert!(cache.take_matching(&token, participant, version, other_width, other_height).is_none());
            }

            prop_assert_eq!(cache.viewport_for(&token, participant), Some((width, height)));
            let taken = cache.take_matching(&token, participant, version, width, height);
            prop_assert!(taken.is_some());
            prop_assert_eq!(taken.unwrap().revision, revision);
            prop_assert!(cache.take_matching(&token, participant, version, width, height).is_none());
            prop_assert_eq!(cache.viewport_for(&token, participant), None);
        }

        #[test]
        fn prop_cache_capacity_evicts_oldest_entries_first(
            capacity in 1usize..=12,
            extra in 1usize..=16,
        ) {
            let total = capacity + extra;
            let mut cache = BaselineCache::new(capacity, RESUME_BASELINE_TTL);
            let mut tokens = Vec::with_capacity(total);
            for rev in 0..total as u64 {
                let token = cache.issue(ScreenBaseline::new(1, rev, 1, 1, 1, test_screen()));
                tokens.push((rev, token));
            }

            let evicted_count = total - capacity;
            for (_, tok) in &tokens[..evicted_count] {
                prop_assert!(cache.take_matching(tok, 1, 1, 1, 1).is_none());
            }
            for (rev, tok) in &tokens[evicted_count..] {
                let taken = cache.take_matching(tok, 1, 1, 1, 1);
                prop_assert!(taken.is_some());
                prop_assert_eq!(taken.unwrap().revision, *rev);
            }
        }
    }
}
