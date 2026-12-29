//! Graph-native conversion on the currency client (#2803; spec §4 `convert`,
//! §5).
//!
//! A graph-native conversion takes both parties, so the single `convert`
//! call of §4 becomes a short exchange between two clients that see each
//! other's events:
//!
//! 1. The offerer signs an offer with [`GraphCurrencyClient::publish_offer`].
//! 2. The taker runs the §5 checks and signs the agreement with
//!    [`GraphCurrencyClient::propose_swap`].
//! 3. The offerer re-runs the checks and countersigns with
//!    [`GraphCurrencyClient::accept_swap`]. The countersigned agreement is the
//!    cap reservation.
//! 4. Each party sends its own leg with [`GraphCurrencyClient::send_swap_leg`].
//! 5. Once both legs apply, the taker records the conversion with
//!    [`GraphCurrencyClient::emit_swap_receipt`].
//!
//! Before either leg exists, both parties can call the swap off with
//! [`GraphCurrencyClient::cancel_swap`]; once both have cancelled, the
//! reservation is released without waiting for the window to close.
//!
//! [`GraphCurrencyClient::swap_state`] reports where a swap stands at any
//! point. Like the rest of this client, these are local projections over the
//! observed event set, not authorization for an external effect.

use p2panda_core::Hash;
use std::collections::HashSet;

use super::{ClientError, GraphCurrencyClient, MutationResult};
use crate::currency::fold::CurrencyFold;
use crate::currency::graph::{CurrencyBinding, TRANSFER_KIND, TokenTransfer, sign_transfer};
use crate::currency::offer::{
    CONVERT_RECEIPT_KIND, OFFER_KIND, TokenConvertReceipt, TokenOffer, sign_convert_receipt,
    sign_offer,
};
use crate::currency::swap::{
    SWAP_AGREEMENT_KIND, SWAP_CANCEL_KIND, SwapAgreement, SwapCancel, SwapState,
    check_offer_frontier, reserved_against_offer, sign_swap_agreement, sign_swap_cancel,
    swap_state,
};
use crate::currency::{IssuerId, author_id, issuer_id};

impl GraphCurrencyClient {
    /// Sign a rate offer from this client's key. Both currencies must be
    /// graph-bound definitions in the local view. Signing does not check the
    /// offerer's balance.
    pub fn publish_offer(&mut self, offer: &TokenOffer) -> Result<Hash, ClientError> {
        let fold = self.fold();
        require_graph_hash(&fold, &offer.from)?;
        require_graph_hash(&fold, &offer.to)?;
        let encoded = offer.body()?;
        let event = sign_offer(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            offer,
            self.frontier()?,
        )?;
        let id = event.id;
        self.record(event, encoded);
        Ok(id)
    }

    /// The taker's side of §5 steps 1–3 and 5: check the cited offer at the
    /// offerer's frontier in this view, count what is already reserved against
    /// it, and sign the agreement. `now` is this client's clock in Unix
    /// seconds; `window_ends` closes the completion window.
    pub fn propose_swap(
        &mut self,
        offer: Hash,
        from_amount: u128,
        now: u64,
        window_ends: u64,
    ) -> Result<SwapAgreement, ClientError> {
        let (offerer, terms) = self.live_offer(&offer)?;
        let reserved = self.reserved_against(&offer, now, None)?;
        // The signature below takes this sequence number, so no two of this
        // taker's proposals share a nonce.
        let nonce = u64::from(self.next_seq()?);
        let agreement = SwapAgreement::for_offer(
            offer,
            &terms,
            offerer,
            issuer_id(&self.key),
            from_amount,
            reserved,
            now,
            window_ends,
            nonce,
        )?;
        self.sign_agreement(&agreement)?;
        Ok(agreement)
    }

    /// The offerer's countersignature. The taker must already have signed;
    /// the offer is checked again at this client's own frontier, with this
    /// agreement left out of the reserved total, and the agreement's terms
    /// must be exactly what the offer yields. Countersigning twice signs
    /// nothing new.
    pub fn accept_swap(
        &mut self,
        agreement: &SwapAgreement,
        now: u64,
    ) -> Result<Hash, ClientError> {
        let me = issuer_id(&self.key);
        if me != agreement.offerer {
            return Err(ClientError::NotSwapParty);
        }
        let id = agreement.id()?;
        if let Some(existing) = self.agreement_signature(&id, &me) {
            return Ok(existing);
        }
        if self.agreement_signature(&id, &agreement.taker).is_none() {
            return Err(ClientError::SwapNotAgreed);
        }
        let (offerer, terms) = self.live_offer(&agreement.offer)?;
        let reserved = self.reserved_against(&agreement.offer, now, Some(&id))?;
        let expected = SwapAgreement::for_offer(
            agreement.offer,
            &terms,
            offerer,
            agreement.taker,
            agreement.from_amount,
            reserved,
            now,
            agreement.window_ends,
            agreement.nonce,
        )?;
        if &expected != agreement {
            return Err(ClientError::SwapMismatch);
        }
        self.sign_agreement(agreement)
    }

    /// Where a swap stands in this view (spec §5 step 6).
    pub fn swap_state(
        &self,
        agreement: &SwapAgreement,
        now: u64,
    ) -> Result<SwapState, ClientError> {
        Ok(swap_state(
            agreement,
            &self.events,
            &self.bodies,
            &self.fold(),
            now,
        )?)
    }

    /// Send this client's own leg of an agreed swap while its window is open.
    /// A leg this client already signed for the agreement is never signed
    /// again, applied or not.
    pub fn send_swap_leg(
        &mut self,
        agreement: &SwapAgreement,
        now: u64,
    ) -> Result<MutationResult, ClientError> {
        let me = issuer_id(&self.key);
        let is_taker = me == agreement.taker;
        if !is_taker && me != agreement.offerer {
            return Err(ClientError::NotSwapParty);
        }
        match self.swap_state(agreement, now)? {
            SwapState::Proposed => return Err(ClientError::SwapNotAgreed),
            SwapState::Open { .. } => {}
            SwapState::Executed { .. } => return Err(ClientError::SwapLegAlreadySent),
            SwapState::Defaulted { .. } | SwapState::Settling { .. } | SwapState::Released => {
                return Err(ClientError::SwapWindowClosed);
            }
        }
        let id = agreement.id()?;
        if self.own_leg(&id).is_some() {
            return Err(ClientError::SwapLegAlreadySent);
        }
        let seq = self.next_seq()?;
        let leg = if is_taker {
            agreement.taker_leg(u64::from(seq))?
        } else {
            agreement.offerer_leg(u64::from(seq))?
        };
        let encoded = leg.body()?;
        let event = sign_transfer(&self.key, seq, self.backlink(), &leg, self.frontier()?)?;
        Ok(self.record_mutation(event, encoded))
    }

    /// The taker's receipt for an executed swap (spec §1.6, §5 step 6). It
    /// names the offerer's latest event in this view as the frontier checked.
    /// Calling it again returns the receipt already signed.
    pub fn emit_swap_receipt(
        &mut self,
        agreement: &SwapAgreement,
        now: u64,
    ) -> Result<Hash, ClientError> {
        if issuer_id(&self.key) != agreement.taker {
            return Err(ClientError::NotSwapParty);
        }
        let id = agreement.id()?;
        if let Some(existing) = self.own_receipt(&id) {
            return Ok(existing);
        }
        let SwapState::Executed {
            taker_leg,
            offerer_leg,
        } = self.swap_state(agreement, now)?
        else {
            return Err(ClientError::SwapNotExecuted);
        };
        let offerer_frontier = self
            .latest_event_of(&agreement.offerer)
            .ok_or(ClientError::SwapNotExecuted)?;
        let receipt = agreement.receipt(offerer_frontier, taker_leg, offerer_leg)?;
        let encoded = receipt.body()?;
        let event = sign_convert_receipt(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            &receipt,
            self.frontier()?,
        )?;
        let event_id = event.id;
        self.record(event, encoded);
        Ok(event_id)
    }

    /// Call off an agreed or proposed swap from this client's side. A swap is
    /// released only once both parties have cancelled and neither leg exists;
    /// a cancellation never undoes a leg that landed. This client refuses to
    /// cancel after signing its own leg. Calling it again returns the
    /// cancellation already signed.
    pub fn cancel_swap(&mut self, agreement: &SwapAgreement) -> Result<Hash, ClientError> {
        let me = issuer_id(&self.key);
        if me != agreement.taker && me != agreement.offerer {
            return Err(ClientError::NotSwapParty);
        }
        let id = agreement.id()?;
        if let Some(existing) = self.own_cancel(&id) {
            return Ok(existing);
        }
        if self.own_leg(&id).is_some() {
            return Err(ClientError::SwapLegAlreadySent);
        }
        let event = sign_swap_cancel(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            agreement,
            self.frontier()?,
        )?;
        let encoded = SwapCancel { agreement: id }.body()?;
        let event_id = event.id;
        self.record(event, encoded);
        Ok(event_id)
    }

    /// The cited offer and its author, if it is live at the author's
    /// frontier in this view (spec §5 steps 1–2).
    fn live_offer(&self, offer: &Hash) -> Result<(IssuerId, TokenOffer), ClientError> {
        let author = self
            .events
            .iter()
            .find(|event| event.id == *offer && event.header.extensions.kind == OFFER_KIND)
            .map(author_id)
            .ok_or(crate::currency::swap::ExecutionError::OfferNotFound)?;
        let offers = self.decoded::<TokenOffer>(OFFER_KIND, Some(&author), TokenOffer::from_body);
        let live = check_offer_frontier(offer, offers.iter().map(|(id, body)| (*id, body)))?;
        Ok((author, live.clone()))
    }

    /// What is reserved against an offer in this view, leaving out `except`.
    fn reserved_against(
        &self,
        offer: &Hash,
        now: u64,
        except: Option<&Hash>,
    ) -> Result<u128, ClientError> {
        let fold = self.fold();
        let mut agreements = Vec::new();
        let mut seen = HashSet::new();
        for (_, agreement) in
            self.decoded::<SwapAgreement>(SWAP_AGREEMENT_KIND, None, SwapAgreement::from_body)
        {
            if agreement.offer != *offer {
                continue;
            }
            let id = agreement.id()?;
            if except != Some(&id) && seen.insert(id) {
                agreements.push(agreement);
            }
        }
        let mut states = Vec::with_capacity(agreements.len());
        for agreement in &agreements {
            let state = swap_state(agreement, &self.events, &self.bodies, &fold, now)?;
            states.push((agreement, state));
        }
        reserved_against_offer(offer, states).ok_or(ClientError::Execution(
            crate::currency::swap::ExecutionError::CapExceeded,
        ))
    }

    fn sign_agreement(&mut self, agreement: &SwapAgreement) -> Result<Hash, ClientError> {
        let encoded = agreement.body()?;
        let event = sign_swap_agreement(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            agreement,
            self.frontier()?,
        )?;
        let id = event.id;
        self.record(event, encoded);
        Ok(id)
    }

    /// The event in which `author` signed the agreement with this ID.
    fn agreement_signature(&self, id: &Hash, author: &IssuerId) -> Option<Hash> {
        self.decoded::<SwapAgreement>(SWAP_AGREEMENT_KIND, Some(author), SwapAgreement::from_body)
            .into_iter()
            .find(|(_, agreement)| agreement.id().ok().as_ref() == Some(id))
            .map(|(event, _)| event)
    }

    /// A leg this client signed for the agreement, applied or not.
    fn own_leg(&self, id: &Hash) -> Option<Hash> {
        let me = issuer_id(&self.key);
        self.decoded::<TokenTransfer>(TRANSFER_KIND, Some(&me), TokenTransfer::from_body)
            .into_iter()
            .find(|(_, transfer)| transfer.agreement.as_ref() == Some(id))
            .map(|(event, _)| event)
    }

    /// A conversion receipt this client signed for the agreement.
    fn own_receipt(&self, id: &Hash) -> Option<Hash> {
        let me = issuer_id(&self.key);
        self.decoded::<TokenConvertReceipt>(
            CONVERT_RECEIPT_KIND,
            Some(&me),
            TokenConvertReceipt::from_body,
        )
        .into_iter()
        .find(|(_, receipt)| receipt.conversion == *id)
        .map(|(event, _)| event)
    }

    /// A cancellation this client signed for the agreement.
    fn own_cancel(&self, id: &Hash) -> Option<Hash> {
        let me = issuer_id(&self.key);
        self.decoded::<SwapCancel>(SWAP_CANCEL_KIND, Some(&me), SwapCancel::from_body)
            .into_iter()
            .find(|(_, cancel)| cancel.agreement == *id)
            .map(|(event, _)| event)
    }

    fn latest_event_of(&self, author: &IssuerId) -> Option<Hash> {
        self.events
            .iter()
            .filter(|event| author_id(event) == *author)
            .max_by_key(|event| event.header.seq_num)
            .map(|event| event.id)
    }

    /// Events of one kind (optionally by one author) whose held body decodes,
    /// in observation order.
    fn decoded<T>(
        &self,
        kind: &str,
        author: Option<&IssuerId>,
        decode: impl Fn(&[u8]) -> Result<T, crate::currency::graph::TokenError>,
    ) -> Vec<(Hash, T)> {
        self.events
            .iter()
            .filter(|event| event.header.extensions.kind == kind)
            .filter(|event| author.is_none_or(|author| author_id(event) == *author))
            .filter_map(|event| {
                let body = self.bodies.get(&event.id)?;
                decode(body).ok().map(|value| (event.id, value))
            })
            .collect()
    }
}

fn require_graph_hash(fold: &CurrencyFold, currency: &Hash) -> Result<(), ClientError> {
    match fold.definition(currency) {
        None => Err(ClientError::UnknownCurrency),
        Some((_, definition)) if definition.binding == CurrencyBinding::Graph => Ok(()),
        Some(_) => Err(ClientError::NotGraphBound),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use p2panda_core::SigningKey;

    use super::*;
    use crate::currency::fold::FoldOutcome;
    use crate::currency::graph::{CurrencyId, SupplyCap};
    use crate::currency::offer::{Rate, Takers};
    use crate::currency::swap::ExecutionError;

    const NOW: u64 = 1_900_000_000;
    const WINDOW_ENDS: u64 = NOW + 600;

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    /// Copy every event `from` holds into `to`.
    fn share(from: &GraphCurrencyClient, to: &mut GraphCurrencyClient) {
        for event in from.events().to_vec() {
            let body = from.bodies().get(&event.id).cloned();
            to.observe(event, body);
        }
    }

    struct Market {
        taker: GraphCurrencyClient,
        offerer: GraphCurrencyClient,
        gold: CurrencyId,
        silver: CurrencyId,
        offer: Hash,
    }

    /// Gold held by the taker, silver by the offerer, and an offer of two
    /// silver per gold, visible to both clients.
    fn market() -> Market {
        let mut issuer = GraphCurrencyClient::new(key(1));
        let mut taker = GraphCurrencyClient::new(key(2));
        let mut offerer = GraphCurrencyClient::new(key(3));
        let gold = issuer
            .define_currency(
                "gold",
                "G",
                0,
                SupplyCap { capped: 1_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        let silver = issuer
            .define_currency(
                "silver",
                "S",
                0,
                SupplyCap { capped: 1_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        issuer.issue(&gold, issuer_id(&key(2)), 100, None).unwrap();
        issuer
            .issue(&silver, issuer_id(&key(3)), 100, None)
            .unwrap();
        share(&issuer, &mut taker);
        share(&issuer, &mut offerer);

        let offer = offerer
            .publish_offer(&TokenOffer {
                from: gold.compact_hash(),
                to: silver.compact_hash(),
                rate: Rate::reduced(2, 1).unwrap(),
                per_tx_cap: 30,
                total_cap: 40,
                expires: NOW + 3_600,
                takers: Takers::Public,
                supersedes: None,
            })
            .unwrap();
        share(&offerer, &mut taker);
        Market {
            taker,
            offerer,
            gold,
            silver,
            offer,
        }
    }

    #[test]
    fn two_clients_complete_a_swap_and_record_it_once() {
        let mut market = market();
        let agreement = market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();
        assert_eq!(agreement.to_amount, 20);
        assert!(matches!(
            market.taker.send_swap_leg(&agreement, NOW),
            Err(ClientError::SwapNotAgreed)
        ));

        share(&market.taker, &mut market.offerer);
        let countersigned = market.offerer.accept_swap(&agreement, NOW).unwrap();
        assert_eq!(
            market.offerer.accept_swap(&agreement, NOW).unwrap(),
            countersigned
        );
        share(&market.offerer, &mut market.taker);

        let taker_leg = market.taker.send_swap_leg(&agreement, NOW).unwrap();
        assert_eq!(taker_leg.outcome, FoldOutcome::Applied);
        assert!(matches!(
            market.taker.send_swap_leg(&agreement, NOW),
            Err(ClientError::SwapLegAlreadySent)
        ));
        share(&market.taker, &mut market.offerer);
        market.offerer.send_swap_leg(&agreement, NOW).unwrap();
        share(&market.offerer, &mut market.taker);

        assert!(matches!(
            market.taker.swap_state(&agreement, NOW).unwrap(),
            SwapState::Executed { .. }
        ));
        let taker_id = issuer_id(&key(2));
        assert_eq!(market.taker.balance(&market.gold, &taker_id).unwrap(), 90);
        assert_eq!(market.taker.balance(&market.silver, &taker_id).unwrap(), 20);

        let receipt = market.taker.emit_swap_receipt(&agreement, NOW).unwrap();
        assert_eq!(
            market.taker.emit_swap_receipt(&agreement, NOW).unwrap(),
            receipt
        );
        let body = market.taker.bodies().get(&receipt).unwrap();
        let decoded = TokenConvertReceipt::from_body(body).unwrap();
        assert_eq!(decoded.conversion, agreement.id().unwrap());
        assert_eq!(decoded.to_amount, 20);
    }

    #[test]
    fn reserved_agreements_hold_the_offer_cap() {
        let mut market = market();
        let first = market
            .taker
            .propose_swap(market.offer, 30, NOW, WINDOW_ENDS)
            .unwrap();
        share(&market.taker, &mut market.offerer);
        market.offerer.accept_swap(&first, NOW).unwrap();
        share(&market.offerer, &mut market.taker);

        // The countersigned first agreement reserves 30 of the 40 cap.
        assert!(matches!(
            market
                .taker
                .propose_swap(market.offer, 20, NOW, WINDOW_ENDS),
            Err(ClientError::Execution(ExecutionError::CapExceeded))
        ));
        market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();

        // Once its window closes with no legs, the reservation is released.
        let later = WINDOW_ENDS + 1;
        market
            .taker
            .propose_swap(market.offer, 30, later, later + 600)
            .unwrap();
    }

    #[test]
    fn duplicate_agreement_signatures_reserve_the_cap_once() {
        let mut market = market();
        let agreement = market
            .taker
            .propose_swap(market.offer, 20, NOW, WINDOW_ENDS)
            .unwrap();
        share(&market.taker, &mut market.offerer);
        market.offerer.accept_swap(&agreement, NOW).unwrap();
        share(&market.offerer, &mut market.taker);

        // Both parties signed the same canonical agreement ID. Its 20 units
        // reserve half the cap, leaving room for one more 20-unit proposal.
        assert_eq!(
            market
                .taker
                .propose_swap(market.offer, 20, NOW, WINDOW_ENDS)
                .unwrap()
                .from_amount,
            20
        );
    }

    #[test]
    fn a_mutual_cancellation_frees_the_cap_before_the_window_closes() {
        let mut market = market();
        let agreement = market
            .taker
            .propose_swap(market.offer, 30, NOW, WINDOW_ENDS)
            .unwrap();
        share(&market.taker, &mut market.offerer);
        market.offerer.accept_swap(&agreement, NOW).unwrap();
        share(&market.offerer, &mut market.taker);

        let cancel = market.taker.cancel_swap(&agreement).unwrap();
        assert_eq!(market.taker.cancel_swap(&agreement).unwrap(), cancel);
        // One side alone does not release the reservation.
        assert!(matches!(
            market.taker.swap_state(&agreement, NOW).unwrap(),
            SwapState::Open { .. }
        ));
        share(&market.taker, &mut market.offerer);
        market.offerer.cancel_swap(&agreement).unwrap();
        share(&market.offerer, &mut market.taker);

        assert_eq!(
            market.taker.swap_state(&agreement, NOW).unwrap(),
            SwapState::Released
        );
        assert!(matches!(
            market.taker.send_swap_leg(&agreement, NOW),
            Err(ClientError::SwapWindowClosed)
        ));
        market
            .taker
            .propose_swap(market.offer, 30, NOW, WINDOW_ENDS)
            .unwrap();
    }

    #[test]
    fn a_party_cannot_cancel_after_sending_its_leg() {
        let mut market = market();
        let agreement = market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();
        share(&market.taker, &mut market.offerer);
        market.offerer.accept_swap(&agreement, NOW).unwrap();
        share(&market.offerer, &mut market.taker);
        market.taker.send_swap_leg(&agreement, NOW).unwrap();
        assert!(matches!(
            market.taker.cancel_swap(&agreement),
            Err(ClientError::SwapLegAlreadySent)
        ));
        let mut outsider = GraphCurrencyClient::new(key(9));
        assert!(matches!(
            outsider.cancel_swap(&agreement),
            Err(ClientError::NotSwapParty)
        ));
    }

    #[test]
    fn two_proposals_on_the_same_terms_are_two_agreements() {
        let mut market = market();
        let first = market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();
        let second = market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();
        assert_ne!(first.nonce, second.nonce);
        assert_ne!(first.id().unwrap(), second.id().unwrap());
        share(&market.taker, &mut market.offerer);
        market.offerer.accept_swap(&first, NOW).unwrap();
        market.offerer.accept_swap(&second, NOW).unwrap();
        share(&market.offerer, &mut market.taker);

        market.taker.send_swap_leg(&first, NOW).unwrap();
        share(&market.taker, &mut market.offerer);
        market.offerer.send_swap_leg(&first, NOW).unwrap();
        share(&market.offerer, &mut market.taker);
        assert!(matches!(
            market.taker.swap_state(&first, NOW).unwrap(),
            SwapState::Executed { .. }
        ));
        // The first conversion's legs do not pay for the second.
        assert_eq!(
            market.taker.swap_state(&second, NOW).unwrap(),
            SwapState::Open {
                taker_leg: None,
                offerer_leg: None
            }
        );
    }

    #[test]
    fn the_offerer_refuses_terms_the_offer_does_not_yield() {
        let mut market = market();
        let agreement = market
            .taker
            .propose_swap(market.offer, 10, NOW, WINDOW_ENDS)
            .unwrap();
        let mut greedy = agreement.clone();
        greedy.to_amount = 25;
        share(&market.taker, &mut market.offerer);
        // The taker never signed the greedy terms.
        assert!(matches!(
            market.offerer.accept_swap(&greedy, NOW),
            Err(ClientError::SwapNotAgreed)
        ));
        assert!(matches!(
            market.taker.accept_swap(&agreement, NOW),
            Err(ClientError::NotSwapParty)
        ));
    }

    #[test]
    fn a_superseded_offer_cannot_be_taken() {
        let mut market = market();
        let mut replacement = TokenOffer {
            from: market.gold.compact_hash(),
            to: market.silver.compact_hash(),
            rate: Rate::reduced(3, 2).unwrap(),
            per_tx_cap: 30,
            total_cap: 40,
            expires: NOW + 3_600,
            takers: Takers::Public,
            supersedes: None,
        };
        replacement.supersedes = Some(market.offer);
        market.offerer.publish_offer(&replacement).unwrap();
        share(&market.offerer, &mut market.taker);
        assert!(matches!(
            market
                .taker
                .propose_swap(market.offer, 10, NOW, WINDOW_ENDS),
            Err(ClientError::Execution(ExecutionError::OfferSuperseded))
        ));
    }
}
