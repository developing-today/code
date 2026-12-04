//! The custody vocabulary: the four states an app may be shown for a
//! piece of content, named verbatim (issue #19126; follow-on to
//! #19097, scoped by the 1811-B-IX verdict on that issue).
//!
//! The hosting-shape contract (`book/design/hosting-shapes.md`,
//! "Hosted backstop / central") obliges every plane: the custody
//! states of `book/research/research-operations.md` — saved / pending
//! / accepted / retained-until — are surfaced to apps verbatim, never
//! paraphrased into vaguer states. The hosted plane's surface landed
//! first (`pkgs/id/hosted-worker/src/custody.ts`, #19106); this module
//! is the native twin: the same four words, the same evidence
//! semantics, one type in the leaf crate the receipt binding already
//! lives in ([`crate::existence_receipt`]).
//!
//! The four states are evidence grades, not lifecycle phases. Each
//! names what the app may show, against the evidence the
//! research-operations client contract requires for showing it:
//!
//! - [`CustodyState::Saved`] — "Saved on this device": the selected
//!   local adapter completed its documented commit boundary.
//! - [`CustodyState::Pending`] — "Delivery pending": a durable local
//!   intent has a target and can be replayed after restart (the
//!   `id-sync` envelope outbox's unfinished entries are this
//!   evidence).
//! - [`CustodyState::Accepted`] — "Accepted by a peer": a named
//!   accepting peer supplied verifiable evidence with an
//!   operation-specific meaning.
//! - [`CustodyState::RetainedUntil`] — "Retained until a stated
//!   time": a valid, scoped commitment binds a peer, object and
//!   time. At expiry the promise is removed; a signed historical
//!   receipt can remain an accurate record of what was promised.
//!
//! A type that invents different semantics per name would break the
//! contract even if it spelled the words right, so this module adds
//! no states and no synonyms: [`CustodyState::from_wire`] refuses
//! every word but the four, and a paraphrase ("stored", "delivered")
//! never maps onto a vaguer known state.
//!
//! The one derivation this crate can already make is from the B19
//! receipt kinds pinned in [`crate::existence_receipt`]: an
//! `accepted` receipt (tag 1) is acceptance evidence and a
//! `retained_until` receipt (tag 2) is a retention commitment, so
//! both map to their custody state. A `verified_present` receipt
//! (tag 3) is a presence assertion — it is evidence about existence,
//! not custody — and maps to no custody state, as does any unknown
//! tag. Receipts are evidence a custody reading can be derived from,
//! never the reading itself: which state an app is shown for an
//! object remains the consuming surface's derivation over all of its
//! evidence, at the strength of the strongest of it.

use crate::existence_receipt::{TAG_ACCEPTED, TAG_RETAINED_UNTIL};

/// One of the four custody states an app may be shown, named with
/// the book's verbatim wire word (see the module docs for the
/// evidence each state requires).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CustodyState {
    /// The local adapter completed its documented commit boundary.
    Saved,
    /// A durable local intent has a target and can be replayed
    /// after restart.
    Pending,
    /// A named accepting peer supplied verifiable evidence.
    Accepted,
    /// A valid, scoped commitment binds a peer, object and time.
    RetainedUntil,
}

/// All four custody states, in the book's order.
pub const CUSTODY_STATES: [CustodyState; 4] = [
    CustodyState::Saved,
    CustodyState::Pending,
    CustodyState::Accepted,
    CustodyState::RetainedUntil,
];

impl CustodyState {
    /// The verbatim wire word: exactly the book's spelling, including
    /// the hyphen in `retained-until`. These strings are the surface
    /// contract; they are pinned character-for-character by the
    /// tests below.
    #[must_use]
    pub fn as_wire(self) -> &'static str {
        match self {
            CustodyState::Saved => "saved",
            CustodyState::Pending => "pending",
            CustodyState::Accepted => "accepted",
            CustodyState::RetainedUntil => "retained-until",
        }
    }

    /// Parse a wire word. Anything that is not one of the four
    /// verbatim states fails closed (`None`): an unknown or
    /// paraphrased word is never mapped onto a vaguer known state.
    #[must_use]
    pub fn from_wire(word: &str) -> Option<CustodyState> {
        CUSTODY_STATES
            .iter()
            .copied()
            .find(|state| state.as_wire() == word)
    }

    /// The custody state a B19 receipt kind is evidence for, if any.
    /// `accepted` (tag 1) and `retained_until` (tag 2) receipts are
    /// custody evidence; `verified_present` (tag 3) asserts presence,
    /// not custody, and unknown tags assert nothing this module
    /// recognises — both yield `None`.
    #[must_use]
    pub fn from_receipt_kind(tag: u8) -> Option<CustodyState> {
        match tag {
            TAG_ACCEPTED => Some(CustodyState::Accepted),
            TAG_RETAINED_UNTIL => Some(CustodyState::RetainedUntil),
            _ => None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::existence_receipt::TAG_VERIFIED_PRESENT;

    #[test]
    fn wire_names_are_the_books_four_words_verbatim() {
        // The oracle is the book text itself (research-operations.md,
        // cited from hosting-shapes.md:47): saved / pending /
        // accepted / retained-until.
        let words: Vec<&str> = CUSTODY_STATES.iter().map(|state| state.as_wire()).collect();
        assert_eq!(words, ["saved", "pending", "accepted", "retained-until"]);
    }

    #[test]
    fn wire_round_trip_is_exact() {
        for state in CUSTODY_STATES {
            assert_eq!(CustodyState::from_wire(state.as_wire()), Some(state));
        }
    }

    #[test]
    fn paraphrases_and_vaguer_words_fail_closed() {
        for word in [
            "stored",
            "delivered",
            "held",
            "retained",
            "retained_until",
            "Saved",
            " saved",
            "",
            "unknown",
            "verified_present",
        ] {
            assert_eq!(CustodyState::from_wire(word), None, "{word}");
        }
    }

    #[test]
    fn receipt_kinds_map_only_where_they_assert_custody() {
        assert_eq!(
            CustodyState::from_receipt_kind(TAG_ACCEPTED),
            Some(CustodyState::Accepted)
        );
        assert_eq!(
            CustodyState::from_receipt_kind(TAG_RETAINED_UNTIL),
            Some(CustodyState::RetainedUntil)
        );
        // Presence is not custody.
        assert_eq!(CustodyState::from_receipt_kind(TAG_VERIFIED_PRESENT), None);
        // Unknown tags assert nothing.
        assert_eq!(CustodyState::from_receipt_kind(0), None);
        assert_eq!(CustodyState::from_receipt_kind(99), None);
    }
}
