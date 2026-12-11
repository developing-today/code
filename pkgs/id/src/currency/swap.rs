//! Graph-native conversion execution (#2803; spec §5).
//!
//! [`check_offer_frontier`] and [`check_execution`] are the executor's checks
//! before any leg exists: the cited offer version must be live at the
//! offerer's frontier (steps 1–2), and the taker must be eligible, the offer
//! unexpired on the executor's clock, the caps unexhausted, and the floored
//! output positive (steps 2–3).
//!
//! A graph-native conversion is not atomic, and this module does not pretend
//! otherwise. Both parties first sign the identical [`SwapAgreement`] body (the
//! #2037 attestation pattern: one `token.swap_agreement` event per party, the
//! agreement's ID being the hash of the shared body). Each leg is then an
//! ordinary `token.transfer` that cites the agreement in its `agreement` field:
//! the taker sends `from_amount` of the `from` currency to the offerer, and the
//! offerer sends `to_amount` of the `to` currency to the taker. The fold moves
//! value only through those two legs; the agreement itself folds nothing.
//!
//! [`swap_state`] reads the agreement's signatures and the fold's verdicts on
//! its legs and classifies the conversion the way §5 step 6 recovery does:
//! executed when both legs applied, defaulted when the window closed with one
//! leg landed, released when it closed with none. The signed agreement is the
//! cap reservation, so [`reserved_against_offer`] counts every agreement that
//! is not released, never receipts alone.
//!
//! Both parties may instead sign a [`SwapCancel`] before any leg applies,
//! which releases the reservation while the window is still open (§5 step 6).
//!
//! Not yet covered: a spread leg (a graph-native agreement carries none; with
//! the offerer as liquidity provider the spread credit nets against its own
//! debit, §2).

use std::collections::BTreeMap;

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::{Deserialize, Serialize};

use crate::chain::Event;
use crate::currency::fold::{CurrencyFold, FoldOutcome};
use crate::currency::graph::{
    TRANSFER_KIND, TokenError, TokenTransfer, canonical_body, decode_body, key_bytes, sign_body,
};
use crate::currency::offer::{OfferError, TokenConvertReceipt, TokenOffer};
use crate::currency::{IssuerId, author_id, issuer_id};

/// Why a conversion cannot execute (spec §4 `convert` errors, graph binding).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExecutionError {
    /// The cited offer is not among the offerer's offers at the frontier read.
    #[error("offer not found at the offerer's frontier")]
    OfferNotFound,
    /// A later offer for the same pair names the cited one in `supersedes`.
    #[error("offer is superseded")]
    OfferSuperseded,
    /// Past `expires` on the executor's own clock.
    #[error("offer is expired")]
    OfferExpired,
    /// Over the per-execution or cumulative cap.
    #[error("offer cap exceeded")]
    CapExceeded,
    /// The taker is not on the offer's taker list.
    #[error("taker is not eligible for this offer")]
    NotEligibleTaker,
    /// A zero source amount, or a destination amount that floors to zero.
    #[error("conversion amount must be positive")]
    ZeroAmount,
    /// The destination amount does not fit in 128 bits.
    #[error("conversion amount overflows")]
    AmountOverflow,
}

/// Spec §5 steps 1–2: the cited offer version must be among the offerer's
/// offers at the frontier the executor read, and no other offer there for the
/// same pair may name it in `supersedes`.
///
/// Pass only that offerer's offers, each with its event ID: supersession is
/// scoped to one author.
pub fn check_offer_frontier<'a>(
    cited: &Hash,
    offers: impl IntoIterator<Item = (Hash, &'a TokenOffer)>,
) -> Result<&'a TokenOffer, ExecutionError> {
    let offers: Vec<(Hash, &TokenOffer)> = offers.into_iter().collect();
    let Some(&(_, offer)) = offers.iter().find(|(id, _)| id == cited) else {
        return Err(ExecutionError::OfferNotFound);
    };
    let superseded = offers.iter().any(|(id, other)| {
        id != cited
            && other.supersedes.as_ref() == Some(cited)
            && other.from == offer.from
            && other.to == offer.to
    });
    if superseded {
        return Err(ExecutionError::OfferSuperseded);
    }
    Ok(offer)
}

/// Spec §5 steps 2–3 for one conversion, returning the `to` amount.
///
/// `executed` is the `from` amount already counted against the offer (see
/// [`reserved_against_offer`]): reservations and executed legs, never
/// receipts alone. `now` is the executor's own clock in Unix seconds; an
/// offer is refused once `now` is past `expires`.
pub fn check_execution(
    offer: &TokenOffer,
    taker: &IssuerId,
    from_amount: u128,
    executed: u128,
    now: u64,
) -> Result<u128, ExecutionError> {
    if now > offer.expires {
        return Err(ExecutionError::OfferExpired);
    }
    if !offer.takers.allows(taker) {
        return Err(ExecutionError::NotEligibleTaker);
    }
    if from_amount == 0 {
        return Err(ExecutionError::ZeroAmount);
    }
    if from_amount > offer.per_tx_cap {
        return Err(ExecutionError::CapExceeded);
    }
    match executed.checked_add(from_amount) {
        Some(total) if total <= offer.total_cap => {}
        _ => return Err(ExecutionError::CapExceeded),
    }
    offer.output(from_amount).map_err(|error| match error {
        TokenError::AmountOverflow => ExecutionError::AmountOverflow,
        _ => ExecutionError::ZeroAmount,
    })
}

/// Event kind carrying one party's signature over a swap agreement.
///
/// The fold ignores this kind; it only participates in causality.
pub const SWAP_AGREEMENT_KIND: &str = "token.swap_agreement";

/// Event kind carrying one party's signature over a swap cancellation.
///
/// The fold ignores this kind; it only participates in causality.
pub const SWAP_CANCEL_KIND: &str = "token.swap_cancel";

/// One party's signature cancelling an agreement (spec §5 step 6).
///
/// The cancellation releases the reservation only when both parties signed it
/// and neither leg has applied; a party must not sign it after sending its
/// leg.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapCancel {
    /// ID of the cancelled agreement.
    pub agreement: Hash,
}

impl SwapCancel {
    /// Canonical CBOR body.
    pub fn body(&self) -> Result<Vec<u8>, TokenError> {
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body.
    pub fn from_body(bytes: &[u8]) -> Result<Self, TokenError> {
        Ok(decode_body(bytes)?)
    }
}

/// Sign one party's cancellation of an agreement. The signer must be the
/// offerer or the taker.
pub fn sign_swap_cancel(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &SwapAgreement,
    after: Vec<Hash>,
) -> Result<Event, TokenError> {
    let signer = issuer_id(key);
    if signer != agreement.offerer && signer != agreement.taker {
        return Err(OfferError::NotAParty.into());
    }
    let body = SwapCancel {
        agreement: agreement.id()?,
    }
    .body()?;
    sign_body(key, seq_num, backlink, &body, SWAP_CANCEL_KIND, after)
}

/// The bilateral agreement both parties sign before either leg exists
/// (spec §5 step 5). For a graph-native swap it is the taker's intent and the
/// cap reservation at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapAgreement {
    /// Event ID of the offer version executed.
    pub offer: Hash,
    /// The offer's author, who receives `from_amount` and sends `to_amount`.
    #[serde(with = "key_bytes")]
    pub offerer: IssuerId,
    /// The party who sends `from_amount` and receives `to_amount`.
    #[serde(with = "key_bytes")]
    pub taker: IssuerId,
    /// Compact reference to the currency the taker gives.
    pub from: Hash,
    /// Compact reference to the currency the taker receives.
    pub to: Hash,
    /// The taker's leg, in `from` minor units.
    pub from_amount: u128,
    /// The offerer's leg, in `to` minor units, already floored at the rate.
    pub to_amount: u128,
    /// Unix epoch seconds (UTC) when the completion window closes.
    pub window_ends: u64,
    /// Chosen by the taker and distinct for every conversion it proposes, so
    /// two conversions on the same terms are two agreements with two IDs and
    /// one's legs never execute the other. The client uses the sequence
    /// number of the taker's own agreement signature.
    pub nonce: u64,
}

impl SwapAgreement {
    /// Run [`check_execution`] (spec §5 steps 2–3) and build the
    /// agreement for one conversion. `executed` is what [`reserved_against_offer`]
    /// counts for this offer; `now` is the executor's own clock; `nonce` is
    /// the taker's per-conversion value ([`SwapAgreement::nonce`]).
    #[allow(clippy::too_many_arguments)]
    pub fn for_offer(
        offer_id: Hash,
        offer: &TokenOffer,
        offerer: IssuerId,
        taker: IssuerId,
        from_amount: u128,
        executed: u128,
        now: u64,
        window_ends: u64,
        nonce: u64,
    ) -> Result<Self, ExecutionError> {
        let to_amount = check_execution(offer, &taker, from_amount, executed, now)?;
        Ok(Self {
            offer: offer_id,
            offerer,
            taker,
            from: offer.from,
            to: offer.to,
            from_amount,
            to_amount,
            window_ends,
            nonce,
        })
    }

    /// Check what the body requires.
    pub fn validate(&self) -> Result<(), TokenError> {
        if self.from_amount == 0 || self.to_amount == 0 {
            return Err(TokenError::ZeroAmount);
        }
        if self.from == self.to {
            return Err(OfferError::SamePair.into());
        }
        if self.offerer == self.taker {
            return Err(OfferError::SelfSwap.into());
        }
        Ok(())
    }

    /// Canonical CBOR body; both parties sign exactly these bytes.
    pub fn body(&self) -> Result<Vec<u8>, TokenError> {
        self.validate()?;
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body and validate it.
    pub fn from_body(bytes: &[u8]) -> Result<Self, TokenError> {
        let agreement: Self = decode_body(bytes)?;
        agreement.validate()?;
        Ok(agreement)
    }

    /// The agreement's ID: the hash of its canonical body, the same for both
    /// parties' signature events.
    pub fn id(&self) -> Result<Hash, TokenError> {
        Ok(Hash::digest(&self.body()?))
    }

    /// The taker's leg: `from_amount` of `from` to the offerer.
    pub fn taker_leg(&self, seq_ref: u64) -> Result<TokenTransfer, TokenError> {
        Ok(TokenTransfer {
            currency: self.from,
            amount: self.from_amount,
            to: self.offerer,
            seq_ref,
            memo: None,
            agreement: Some(self.id()?),
        })
    }

    /// The offerer's leg: `to_amount` of `to` to the taker.
    pub fn offerer_leg(&self, seq_ref: u64) -> Result<TokenTransfer, TokenError> {
        Ok(TokenTransfer {
            currency: self.to,
            amount: self.to_amount,
            to: self.taker,
            seq_ref,
            memo: None,
            agreement: Some(self.id()?),
        })
    }

    /// The receipt for an executed swap (spec §1.6). For a graph-native swap
    /// the agreement is both the taker's intent and the conversion ID.
    pub fn receipt(
        &self,
        offerer_frontier: Hash,
        leg_a: Hash,
        leg_b: Hash,
    ) -> Result<TokenConvertReceipt, TokenError> {
        let id = self.id()?;
        Ok(TokenConvertReceipt {
            offer: self.offer,
            taker: self.taker,
            taker_intent: id,
            offerer_frontier,
            from_amount: self.from_amount,
            to_amount: self.to_amount,
            spread_amount: 0,
            leg_a,
            leg_b,
            conversion: id,
        })
    }
}

/// Sign one party's copy of a swap agreement. The signer must be the offerer
/// or the taker.
pub fn sign_swap_agreement(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &SwapAgreement,
    after: Vec<Hash>,
) -> Result<Event, TokenError> {
    let signer = issuer_id(key);
    if signer != agreement.offerer && signer != agreement.taker {
        return Err(OfferError::NotAParty.into());
    }
    let body = agreement.body()?;
    sign_body(key, seq_num, backlink, &body, SWAP_AGREEMENT_KIND, after)
}

/// Where a swap stands, read from its signatures and the fold (spec §5
/// steps 5–6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapState {
    /// Not yet signed by both parties. Reserves nothing, and no leg should
    /// be sent against it.
    Proposed,
    /// Both signed; the window is open and at most one leg has applied. The
    /// reservation holds.
    Open {
        /// The taker's applied leg, if it landed.
        taker_leg: Option<Hash>,
        /// The offerer's applied leg, if it landed.
        offerer_leg: Option<Hash>,
    },
    /// Both legs applied: the conversion executed and a receipt is due.
    Executed {
        /// The taker's applied leg (`leg_a`).
        taker_leg: Hash,
        /// The offerer's applied leg (`leg_b`).
        offerer_leg: Hash,
    },
    /// The window closed with only one leg applied. No receipt may be
    /// emitted; the agreement and the landed leg stand as the signed claim
    /// against the defaulter (`CounterpartyLegMissing`), and the reservation
    /// is kept.
    Defaulted {
        /// The leg that landed.
        landed: Hash,
        /// Who failed to send their leg.
        defaulter: IssuerId,
    },
    /// The window closed (or both parties cancelled) with a leg still
    /// missing, and a matching leg for the missing side is undecided: the
    /// fold holds it as pending until its ancestry is observed, so it may
    /// yet apply. The reservation holds until it is decided.
    Settling {
        /// The taker's applied leg, if it landed.
        taker_leg: Option<Hash>,
        /// The offerer's applied leg, if it landed.
        offerer_leg: Option<Hash>,
    },
    /// The window closed with neither leg applied, or both parties signed a
    /// cancellation before either leg applied, and no leg citing the
    /// agreement can still apply: the reservation is released.
    Released,
}

impl SwapState {
    /// Whether this swap still counts against the offer's caps.
    pub const fn reserves(&self) -> bool {
        !matches!(self, Self::Proposed | Self::Released)
    }
}

/// Classify one agreement over a folded event set.
///
/// An agreement signature counts only when its body matches the header's
/// signed payload hash and its author is a party. A leg counts only when it
/// cites the agreement, is authored by the right party, carries the agreed
/// currency, amount and recipient, and the fold applied it. Absence of legs
/// is never definitive while the window is open (`now <= window_ends` on the
/// executor's clock), nor while a matching leg is still undecided in the
/// fold: such a leg keeps the reservation ([`SwapState::Settling`]).
pub fn swap_state(
    agreement: &SwapAgreement,
    events: &[Event],
    bodies: &BTreeMap<Hash, Vec<u8>>,
    fold: &CurrencyFold,
    now: u64,
) -> Result<SwapState, TokenError> {
    let body = agreement.body()?;
    let id = Hash::digest(&body);
    let mut offerer_signed = false;
    let mut taker_signed = false;
    let mut offerer_cancelled = false;
    let mut taker_cancelled = false;
    let mut taker_leg = None;
    let mut offerer_leg = None;
    let mut taker_undecided = false;
    let mut offerer_undecided = false;

    for event in events {
        let Some(event_body) = bodies.get(&event.id) else {
            continue;
        };
        if event.header.payload_hash != Some(Hash::digest(event_body)) {
            continue;
        }
        let author = author_id(event);
        match event.header.extensions.kind.as_str() {
            SWAP_AGREEMENT_KIND if event_body.as_slice() == body.as_slice() => {
                offerer_signed |= author == agreement.offerer;
                taker_signed |= author == agreement.taker;
            }
            SWAP_CANCEL_KIND => {
                if SwapCancel::from_body(event_body).is_ok_and(|cancel| cancel.agreement == id) {
                    offerer_cancelled |= author == agreement.offerer;
                    taker_cancelled |= author == agreement.taker;
                }
            }
            TRANSFER_KIND => {
                let Ok(transfer) = TokenTransfer::from_body(event_body) else {
                    continue;
                };
                if transfer.agreement != Some(id) {
                    continue;
                }
                let is_taker_leg = author == agreement.taker
                    && transfer.currency == agreement.from
                    && transfer.amount == agreement.from_amount
                    && transfer.to == agreement.offerer;
                let is_offerer_leg = author == agreement.offerer
                    && transfer.currency == agreement.to
                    && transfer.amount == agreement.to_amount
                    && transfer.to == agreement.taker;
                match fold.outcome(&event.id) {
                    Some(FoldOutcome::Applied) => {
                        if is_taker_leg && taker_leg.is_none() {
                            taker_leg = Some(event.id);
                        } else if is_offerer_leg && offerer_leg.is_none() {
                            offerer_leg = Some(event.id);
                        }
                    }
                    // Not yet decidable (or not yet folded): it may still
                    // apply, so it is not absence.
                    Some(FoldOutcome::Pending) | None => {
                        taker_undecided |= is_taker_leg;
                        offerer_undecided |= is_offerer_leg;
                    }
                    Some(_) => {}
                }
            }
            _ => {}
        }
    }

    if !(offerer_signed && taker_signed) {
        return Ok(SwapState::Proposed);
    }
    let cancelled = offerer_cancelled && taker_cancelled;
    let window_open = now <= agreement.window_ends;
    let undecided =
        (taker_leg.is_none() && taker_undecided) || (offerer_leg.is_none() && offerer_undecided);
    Ok(match (taker_leg, offerer_leg) {
        (Some(taker_leg), Some(offerer_leg)) => SwapState::Executed {
            taker_leg,
            offerer_leg,
        },
        // A leg that may still apply outlasts both a cancellation and the
        // window: the reservation holds until it is decided.
        (taker_leg, offerer_leg) if undecided && window_open => SwapState::Open {
            taker_leg,
            offerer_leg,
        },
        (taker_leg, offerer_leg) if undecided => SwapState::Settling {
            taker_leg,
            offerer_leg,
        },
        (None, None) if cancelled => SwapState::Released,
        (taker_leg, offerer_leg) if window_open => SwapState::Open {
            taker_leg,
            offerer_leg,
        },
        (Some(landed), None) => SwapState::Defaulted {
            landed,
            defaulter: agreement.offerer,
        },
        (None, Some(landed)) => SwapState::Defaulted {
            landed,
            defaulter: agreement.taker,
        },
        (None, None) => SwapState::Released,
    })
}

/// The `from` amount counted against one offer's caps (spec §5 step 6):
/// every agreement citing it that still reserves, executed or not. `None` on
/// overflow.
pub fn reserved_against_offer<'a>(
    offer: &Hash,
    swaps: impl IntoIterator<Item = (&'a SwapAgreement, SwapState)>,
) -> Option<u128> {
    swaps
        .into_iter()
        .filter(|(agreement, state)| agreement.offer == *offer && state.reserves())
        .try_fold(0u128, |total, (agreement, _)| {
            total.checked_add(agreement.from_amount)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::currency::fold::fold_events;
    use crate::currency::graph::{
        CurrencyBinding, CurrencyDefinition, CurrencyId, SupplyCap, TokenIssue, sign_definition,
        sign_issue, sign_transfer,
    };
    use crate::currency::offer::{Rate, Takers, sign_offer};

    const WINDOW_ENDS: u64 = 1_900_000_600;
    const NOW: u64 = 1_900_000_000;

    fn issuer() -> SigningKey {
        SigningKey::from_bytes(&[1; 32])
    }

    fn taker() -> SigningKey {
        SigningKey::from_bytes(&[2; 32])
    }

    fn offerer() -> SigningKey {
        SigningKey::from_bytes(&[3; 32])
    }

    fn definition(name: &str) -> CurrencyDefinition {
        CurrencyDefinition {
            name: name.to_owned(),
            symbol: name.to_uppercase(),
            scale: 0,
            supply: SupplyCap { capped: 1_000 },
            binding: CurrencyBinding::Graph,
            memo: None,
        }
    }

    /// Gold issued to the taker, silver to the offerer, an offer of 2 silver
    /// per gold, and both parties' signatures on a 10-gold agreement.
    struct Swap {
        events: Vec<Event>,
        bodies: BTreeMap<Hash, Vec<u8>>,
        agreement: SwapAgreement,
        gold_issue: Hash,
        silver_issue: Hash,
        taker_signature: Hash,
        offerer_signature: Hash,
    }

    fn swap() -> Swap {
        let mut events = Vec::new();
        let mut bodies = BTreeMap::new();
        let mut keep = |event: Event, body: Vec<u8>| {
            bodies.insert(event.id, body);
            events.push(event.clone());
            event.id
        };

        let gold_def = definition("gold");
        let silver_def = definition("silver");
        let (gold, gold_event) = sign_definition(&issuer(), 0, None, &gold_def, vec![]).unwrap();
        let gold_define = keep(gold_event, gold_def.body().unwrap());
        let (silver, silver_event) = sign_definition(
            &issuer(),
            1,
            Some(gold_define),
            &silver_def,
            vec![gold_define],
        )
        .unwrap();
        let silver_define = keep(silver_event, silver_def.body().unwrap());
        let issue = |currency: &CurrencyId, to: &SigningKey| TokenIssue {
            currency: currency.compact_hash(),
            amount: 100,
            to: issuer_id(to),
            memo: None,
        };
        let gold_body = issue(&gold, &taker());
        let gold_issue = keep(
            sign_issue(
                &issuer(),
                2,
                Some(silver_define),
                &gold,
                &gold_body,
                vec![silver_define],
            )
            .unwrap(),
            gold_body.body().unwrap(),
        );
        let silver_body = issue(&silver, &offerer());
        let silver_issue = keep(
            sign_issue(
                &issuer(),
                3,
                Some(gold_issue),
                &silver,
                &silver_body,
                vec![gold_issue],
            )
            .unwrap(),
            silver_body.body().unwrap(),
        );

        let offer = TokenOffer {
            from: gold.compact_hash(),
            to: silver.compact_hash(),
            rate: Rate::reduced(2, 1).unwrap(),
            per_tx_cap: 50,
            total_cap: 100,
            expires: NOW + 3_600,
            takers: Takers::Public,
            supersedes: None,
        };
        let offer_event = sign_offer(&offerer(), 0, None, &offer, vec![]).unwrap();
        let offer_id = keep(offer_event, offer.body().unwrap());

        let agreement = SwapAgreement::for_offer(
            offer_id,
            &offer,
            issuer_id(&offerer()),
            issuer_id(&taker()),
            10,
            0,
            NOW,
            WINDOW_ENDS,
            0,
        )
        .unwrap();
        assert_eq!(agreement.to_amount, 20);
        let body = agreement.body().unwrap();
        let taker_signature = keep(
            sign_swap_agreement(&taker(), 0, None, &agreement, vec![offer_id]).unwrap(),
            body.clone(),
        );
        let offerer_signature = keep(
            sign_swap_agreement(
                &offerer(),
                1,
                Some(offer_id),
                &agreement,
                vec![offer_id, taker_signature],
            )
            .unwrap(),
            body,
        );

        Swap {
            events,
            bodies,
            agreement,
            gold_issue,
            silver_issue,
            taker_signature,
            offerer_signature,
        }
    }

    impl Swap {
        fn taker_leg(&mut self) -> Hash {
            let leg = self.agreement.taker_leg(1).unwrap();
            let event = sign_transfer(
                &taker(),
                1,
                Some(self.taker_signature),
                &leg,
                vec![self.gold_issue, self.taker_signature],
            )
            .unwrap();
            self.bodies.insert(event.id, leg.body().unwrap());
            self.events.push(event.clone());
            event.id
        }

        fn offerer_leg(&mut self) -> Hash {
            let leg = self.agreement.offerer_leg(2).unwrap();
            let event = sign_transfer(
                &offerer(),
                2,
                Some(self.offerer_signature),
                &leg,
                vec![self.silver_issue, self.offerer_signature],
            )
            .unwrap();
            self.bodies.insert(event.id, leg.body().unwrap());
            self.events.push(event.clone());
            event.id
        }

        fn state(&self, now: u64) -> SwapState {
            let fold = fold_events(&self.events, &self.bodies);
            swap_state(&self.agreement, &self.events, &self.bodies, &fold, now).unwrap()
        }
    }

    #[test]
    fn agreement_bodies_round_trip_and_refuse_bad_shapes() {
        let agreement = swap().agreement;
        assert_eq!(
            SwapAgreement::from_body(&agreement.body().unwrap()).unwrap(),
            agreement
        );
        let mut self_swap = agreement.clone();
        self_swap.taker = self_swap.offerer;
        assert!(matches!(
            self_swap.body(),
            Err(TokenError::Offer(OfferError::SelfSwap))
        ));
        let mut zero = agreement.clone();
        zero.to_amount = 0;
        assert!(matches!(zero.body(), Err(TokenError::ZeroAmount)));
        assert!(matches!(
            sign_swap_agreement(&issuer(), 0, None, &agreement, vec![]),
            Err(TokenError::Offer(OfferError::NotAParty))
        ));
    }

    #[test]
    fn both_legs_execute_the_swap_and_move_both_balances() {
        let mut swap = swap();
        let taker_leg = swap.taker_leg();
        let offerer_leg = swap.offerer_leg();
        assert_eq!(
            swap.state(NOW),
            SwapState::Executed {
                taker_leg,
                offerer_leg
            }
        );

        let fold = fold_events(&swap.events, &swap.bodies);
        let taker_id = issuer_id(&taker());
        let offerer_id = issuer_id(&offerer());
        assert_eq!(fold.balance(&swap.agreement.from, &taker_id), 90);
        assert_eq!(fold.balance(&swap.agreement.from, &offerer_id), 10);
        assert_eq!(fold.balance(&swap.agreement.to, &taker_id), 20);
        assert_eq!(fold.balance(&swap.agreement.to, &offerer_id), 80);

        let receipt = swap
            .agreement
            .receipt(swap.offerer_signature, taker_leg, offerer_leg)
            .unwrap();
        assert_eq!(receipt.taker_intent, swap.agreement.id().unwrap());
        assert_eq!(receipt.to_amount, 20);
    }

    #[test]
    fn one_signature_is_only_proposed() {
        let mut swap = swap();
        let signature = swap.offerer_signature;
        swap.events.retain(|event| event.id != signature);
        assert_eq!(swap.state(NOW), SwapState::Proposed);
        assert!(!SwapState::Proposed.reserves());
    }

    #[test]
    fn a_missing_leg_stays_open_then_defaults_after_the_window() {
        let mut swap = swap();
        let taker_leg = swap.taker_leg();
        assert_eq!(
            swap.state(WINDOW_ENDS),
            SwapState::Open {
                taker_leg: Some(taker_leg),
                offerer_leg: None
            }
        );
        assert_eq!(
            swap.state(WINDOW_ENDS + 1),
            SwapState::Defaulted {
                landed: taker_leg,
                defaulter: issuer_id(&offerer())
            }
        );
    }

    #[test]
    fn no_legs_release_only_after_the_window() {
        let swap = swap();
        assert_eq!(
            swap.state(NOW),
            SwapState::Open {
                taker_leg: None,
                offerer_leg: None
            }
        );
        assert_eq!(swap.state(WINDOW_ENDS + 1), SwapState::Released);
    }

    #[test]
    fn a_second_conversion_on_the_same_terms_is_its_own_agreement() {
        let mut swap = swap();
        let mut second = swap.agreement.clone();
        second.nonce = 1;
        assert_ne!(second.id().unwrap(), swap.agreement.id().unwrap());
        let body = second.body().unwrap();
        let mut signatures = Vec::new();
        for (key, seq, backlink) in [
            (taker(), 1, swap.taker_signature),
            (offerer(), 2, swap.offerer_signature),
        ] {
            let event =
                sign_swap_agreement(&key, seq, Some(backlink), &second, vec![backlink]).unwrap();
            signatures.push(event.id);
            swap.bodies.insert(event.id, body.clone());
            swap.events.push(event);
        }

        // Both legs of the first agreement land; they execute it alone.
        let leg = swap.agreement.taker_leg(2).unwrap();
        let event = sign_transfer(
            &taker(),
            2,
            Some(signatures[0]),
            &leg,
            vec![swap.gold_issue, signatures[0]],
        )
        .unwrap();
        let taker_leg = event.id;
        swap.bodies.insert(event.id, leg.body().unwrap());
        swap.events.push(event);
        let leg = swap.agreement.offerer_leg(3).unwrap();
        let event = sign_transfer(
            &offerer(),
            3,
            Some(signatures[1]),
            &leg,
            vec![swap.silver_issue, signatures[1]],
        )
        .unwrap();
        let offerer_leg = event.id;
        swap.bodies.insert(event.id, leg.body().unwrap());
        swap.events.push(event);

        assert_eq!(
            swap.state(NOW),
            SwapState::Executed {
                taker_leg,
                offerer_leg
            }
        );
        let fold = fold_events(&swap.events, &swap.bodies);
        assert_eq!(
            swap_state(&second, &swap.events, &swap.bodies, &fold, WINDOW_ENDS + 1).unwrap(),
            SwapState::Released
        );
    }

    #[test]
    fn an_undecided_leg_keeps_the_reservation_past_the_window_and_a_cancel() {
        let mut swap = swap();
        let leg = swap.agreement.taker_leg(1).unwrap();
        // Its ancestry cites an event this view has not seen, so the fold
        // holds it as pending.
        let event = sign_transfer(
            &taker(),
            1,
            Some(swap.taker_signature),
            &leg,
            vec![
                swap.gold_issue,
                swap.taker_signature,
                Hash::digest(b"not yet observed"),
            ],
        )
        .unwrap();
        let pending = event.id;
        swap.bodies.insert(event.id, leg.body().unwrap());
        swap.events.push(event);
        let fold = fold_events(&swap.events, &swap.bodies);
        assert_eq!(fold.outcome(&pending), Some(FoldOutcome::Pending));

        let settling = SwapState::Settling {
            taker_leg: None,
            offerer_leg: None,
        };
        assert_eq!(swap.state(WINDOW_ENDS + 1), settling);
        assert!(settling.reserves());

        for (key, seq, backlink) in [
            (taker(), 2, pending),
            (offerer(), 2, swap.offerer_signature),
        ] {
            let event =
                sign_swap_cancel(&key, seq, Some(backlink), &swap.agreement, vec![backlink])
                    .unwrap();
            let body = SwapCancel {
                agreement: swap.agreement.id().unwrap(),
            }
            .body()
            .unwrap();
            swap.bodies.insert(event.id, body);
            swap.events.push(event);
        }
        // Both parties cancelled, but the leg may still apply.
        assert_eq!(
            swap.state(NOW),
            SwapState::Open {
                taker_leg: None,
                offerer_leg: None
            }
        );
        assert_eq!(swap.state(WINDOW_ENDS + 1), settling);
    }

    #[test]
    fn a_leg_with_the_wrong_amount_is_not_a_leg() {
        let mut swap = swap();
        let mut leg = swap.agreement.taker_leg(1).unwrap();
        leg.amount = 9;
        let event = sign_transfer(
            &taker(),
            1,
            Some(swap.taker_signature),
            &leg,
            vec![swap.gold_issue, swap.taker_signature],
        )
        .unwrap();
        swap.bodies.insert(event.id, leg.body().unwrap());
        swap.events.push(event);
        assert_eq!(swap.state(WINDOW_ENDS + 1), SwapState::Released);
    }

    #[test]
    fn reservations_count_every_live_agreement_for_the_offer() {
        let swap = swap();
        let mut other = swap.agreement.clone();
        other.offer = Hash::digest(b"another offer");
        let swaps = [
            (&swap.agreement, SwapState::Released),
            (
                &swap.agreement,
                SwapState::Open {
                    taker_leg: None,
                    offerer_leg: None,
                },
            ),
            (
                &swap.agreement,
                SwapState::Defaulted {
                    landed: Hash::digest(b"leg"),
                    defaulter: swap.agreement.offerer,
                },
            ),
            (&other, SwapState::Released),
            (
                &other,
                SwapState::Open {
                    taker_leg: None,
                    offerer_leg: None,
                },
            ),
        ];
        assert_eq!(
            reserved_against_offer(&swap.agreement.offer, swaps),
            Some(20)
        );
    }

    fn offer_with(takers: Takers) -> TokenOffer {
        TokenOffer {
            from: Hash::digest(b"gold"),
            to: Hash::digest(b"silver"),
            rate: Rate::reduced(1, 2).unwrap(),
            per_tx_cap: 1_000,
            total_cap: 5_000,
            expires: NOW + 3_600,
            takers,
            supersedes: None,
        }
    }

    #[test]
    fn execution_checks_cover_steps_two_and_three() {
        let taker_id = issuer_id(&taker());
        let stranger = issuer_id(&issuer());
        let public = offer_with(Takers::Public);

        assert_eq!(check_execution(&public, &taker_id, 7, 0, NOW), Ok(3));
        assert_eq!(
            check_execution(&public, &taker_id, 1, 0, NOW),
            Err(ExecutionError::ZeroAmount)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 0, 0, NOW),
            Err(ExecutionError::ZeroAmount)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 1_001, 0, NOW),
            Err(ExecutionError::CapExceeded)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 1_000, 4_000, NOW),
            Ok(500)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 1_000, 4_001, NOW),
            Err(ExecutionError::CapExceeded)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 10, u128::MAX, NOW),
            Err(ExecutionError::CapExceeded)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 10, 0, public.expires),
            Ok(5)
        );
        assert_eq!(
            check_execution(&public, &taker_id, 10, 0, public.expires + 1),
            Err(ExecutionError::OfferExpired)
        );

        let listed = offer_with(Takers::Only(vec![taker_id]));
        assert_eq!(check_execution(&listed, &taker_id, 10, 0, NOW), Ok(5));
        assert_eq!(
            check_execution(&listed, &stranger, 10, 0, NOW),
            Err(ExecutionError::NotEligibleTaker)
        );
    }

    #[test]
    fn frontier_check_refuses_missing_and_superseded_versions() {
        let first = offer_with(Takers::Public);
        let first_id = Hash::digest(b"first");
        let mut second = offer_with(Takers::Public);
        second.rate = Rate::reduced(2, 3).unwrap();
        second.supersedes = Some(first_id);
        let second_id = Hash::digest(b"second");
        let mut other_pair = offer_with(Takers::Public);
        other_pair.to = Hash::digest(b"copper");
        other_pair.supersedes = Some(second_id);

        let offers = [
            (first_id, &first),
            (second_id, &second),
            (Hash::digest(b"third"), &other_pair),
        ];
        assert_eq!(
            check_offer_frontier(&first_id, offers),
            Err(ExecutionError::OfferSuperseded)
        );
        assert_eq!(check_offer_frontier(&second_id, offers), Ok(&second));
        assert_eq!(
            check_offer_frontier(&Hash::digest(b"missing"), offers),
            Err(ExecutionError::OfferNotFound)
        );
    }

    #[test]
    fn a_mutual_cancellation_releases_only_before_any_leg() {
        let mut swap = swap();
        let cancel_by = |swap: &mut Swap, key: &SigningKey, seq: u32, backlink: Hash| {
            let event = sign_swap_cancel(key, seq, Some(backlink), &swap.agreement, vec![backlink])
                .unwrap();
            let body = SwapCancel {
                agreement: swap.agreement.id().unwrap(),
            }
            .body()
            .unwrap();
            swap.bodies.insert(event.id, body);
            swap.events.push(event.clone());
            event.id
        };
        let taker_signature = swap.taker_signature;
        cancel_by(&mut swap, &taker(), 1, taker_signature);
        assert!(matches!(swap.state(NOW), SwapState::Open { .. }));
        let offerer_signature = swap.offerer_signature;
        cancel_by(&mut swap, &offerer(), 2, offerer_signature);
        assert_eq!(swap.state(NOW), SwapState::Released);
        assert!(matches!(
            sign_swap_cancel(&issuer(), 0, None, &swap.agreement, vec![]),
            Err(TokenError::Offer(OfferError::NotAParty))
        ));
    }

    #[test]
    fn a_cancellation_does_not_undo_a_landed_leg() {
        let mut swap = swap();
        let landed = swap.taker_leg();
        let offerer_signature = swap.offerer_signature;
        for (key, seq, backlink) in [(taker(), 2, landed), (offerer(), 2, offerer_signature)] {
            let event =
                sign_swap_cancel(&key, seq, Some(backlink), &swap.agreement, vec![backlink])
                    .unwrap();
            let body = SwapCancel {
                agreement: swap.agreement.id().unwrap(),
            }
            .body()
            .unwrap();
            swap.bodies.insert(event.id, body);
            swap.events.push(event);
        }
        assert_eq!(
            swap.state(WINDOW_ENDS + 1),
            SwapState::Defaulted {
                landed,
                defaulter: issuer_id(&offerer())
            }
        );
    }
}
