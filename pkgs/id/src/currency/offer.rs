//! Graph-native conversion offers and receipts (#2803; spec §1.5, §1.6, §5).
//!
//! This module defines the canonical-CBOR bodies and signing helpers for
//! `token.offer` and `token.convert_receipt`, and the pure checks an executor
//! runs before any leg exists: citing a live offer version (§5 step 1),
//! supersession (step 2), and eligibility, caps, expiry and the exact
//! rational amount with zero-output rejection (step 3).
//!
//! It does not execute a swap: the bilateral agreement, the two legs, cap
//! reservations and recovery (§5 steps 5–6) are later work. The fold never
//! applies these kinds. A graph-native conversion moves value only through its
//! two `token.transfer` legs, and its receipt is their record, not a third
//! movement (spec §2, conversion fold).

use std::collections::HashSet;
use std::fmt;

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::chain::Event;
use crate::currency::IssuerId;
use crate::currency::graph::{
    BodyError, TokenError, canonical_body, decode_body, key_bytes, sign_body,
};

/// Event kind carrying a one-directional rate offer (spec §1.5).
pub const OFFER_KIND: &str = "token.offer";
/// Event kind carrying an executed conversion's receipt (spec §1.6).
///
/// The fold never applies this kind for graph-native conversions: the two
/// transfer legs it names are the movements.
pub const CONVERT_RECEIPT_KIND: &str = "token.convert_receipt";

/// An exact rate: destination minor units per source minor unit (spec §0, §1.5).
///
/// Stored gcd-reduced so that equal rates have identical encodings and
/// therefore identical object IDs. No float appears anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    /// Numerator.
    pub num: u128,
    /// Denominator; never zero.
    pub den: u128,
}

impl Rate {
    /// Build a rate and reduce it to lowest terms.
    pub fn new(num: u128, den: u128) -> Result<Self, OfferError> {
        if den == 0 {
            return Err(OfferError::ZeroDenominator);
        }
        if num == 0 {
            return Err(OfferError::ZeroRate);
        }
        let divisor = gcd(num, den);
        Ok(Self {
            num: num / divisor,
            den: den / divisor,
        })
    }

    /// Check the stored form: positive, non-zero denominator, gcd-reduced.
    pub fn validate(&self) -> Result<(), OfferError> {
        if self.den == 0 {
            return Err(OfferError::ZeroDenominator);
        }
        if self.num == 0 {
            return Err(OfferError::ZeroRate);
        }
        if gcd(self.num, self.den) != 1 {
            return Err(OfferError::RateNotReduced);
        }
        Ok(())
    }

    /// `floor(amount × num / den)` in minor units, with no scale adjustment
    /// (spec §5 step 3). The floor is the liquidity provider's favour. `None`
    /// when the result does not fit in `u128`.
    pub fn apply(&self, amount: u128) -> Option<u128> {
        mul_div_floor(amount, self.num, self.den)
    }
}

/// Who may take an offer (spec §1.5 `takers`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferTakers {
    /// Anyone.
    Public,
    /// Only these verifying keys.
    Keys(Vec<IssuerId>),
}

impl OfferTakers {
    /// Whether `taker` may execute against the offer.
    pub fn admits(&self, taker: &IssuerId) -> bool {
        match self {
            Self::Public => true,
            Self::Keys(keys) => keys.contains(taker),
        }
    }

    fn validate(&self) -> Result<(), OfferError> {
        if let Self::Keys(keys) = self {
            if keys.is_empty() {
                return Err(OfferError::NoTakers);
            }
            let mut seen = HashSet::with_capacity(keys.len());
            if !keys.iter().all(|key| seen.insert(key)) {
                return Err(OfferError::DuplicateTaker);
            }
        }
        Ok(())
    }
}

struct KeyWire<'a>(&'a IssuerId);

impl Serialize for KeyWire<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        key_bytes::serialize(self.0, serializer)
    }
}

struct OwnedKeyWire(IssuerId);

impl<'de> Deserialize<'de> for OwnedKeyWire {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        key_bytes::deserialize(deserializer).map(Self)
    }
}

impl Serialize for OfferTakers {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Public => serializer.serialize_str("public"),
            Self::Keys(keys) => {
                let mut seq = serializer.serialize_seq(Some(keys.len()))?;
                for key in keys {
                    seq.serialize_element(&KeyWire(key))?;
                }
                seq.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for OfferTakers {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TakersVisitor;

        impl<'de> Visitor<'de> for TakersVisitor {
            type Value = OfferTakers;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("\"public\" or a list of 32-byte verifying keys")
            }

            fn visit_str<E>(self, name: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                if name == "public" {
                    Ok(OfferTakers::Public)
                } else {
                    Err(E::custom(format!("unknown takers value {name:?}")))
                }
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut keys = Vec::new();
                while let Some(OwnedKeyWire(key)) = seq.next_element()? {
                    keys.push(key);
                }
                Ok(OfferTakers::Keys(keys))
            }
        }

        deserializer.deserialize_any(TakersVisitor)
    }
}

/// A one-directional rate offer signed by the offerer (spec §1.5).
///
/// It says nothing about the reverse rate. It is revoked only by a later offer
/// for the same pair that names it in `supersedes`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenOffer {
    /// Compact reference to the currency given.
    pub from: Hash,
    /// Compact reference to the currency received.
    pub to: Hash,
    /// Destination minor units per source minor unit.
    pub rate: Rate,
    /// Most `from` minor units per execution.
    pub per_tx_cap: u128,
    /// Most cumulative `from` minor units across all executions.
    pub total_cap: u128,
    /// Unix epoch seconds (UTC) after which executions are invalid; judged on
    /// the executor's own clock, never a fold input.
    pub expires: u64,
    /// Eligible takers.
    pub takers: OfferTakers,
    /// The earlier offer by the same offerer for the same pair that this one replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<Hash>,
}

impl TokenOffer {
    /// Check everything the wire format requires.
    pub fn validate(&self) -> Result<(), OfferError> {
        if self.from == self.to {
            return Err(OfferError::SamePair);
        }
        self.rate.validate()?;
        self.takers.validate()
    }

    /// Canonical CBOR body.
    pub fn body(&self) -> Result<Vec<u8>, OfferError> {
        self.validate()?;
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body and validate it.
    pub fn from_body(bytes: &[u8]) -> Result<Self, OfferError> {
        let offer: Self = decode_body(bytes)?;
        offer.validate()?;
        Ok(offer)
    }

    /// The executor's pre-execution checks for one conversion (spec §5 steps
    /// 2–3), returning the `to` amount the taker receives.
    ///
    /// `executed` is the `from` amount already counted against this offer:
    /// receipts, outstanding reservations and executed-but-unreceipted legs
    /// (§5 step 6), never receipts alone. `now` is the executor's own clock in
    /// Unix epoch seconds. Supersession needs the offerer's frontier and is
    /// checked separately by [`check_offer_frontier`].
    pub fn quote(
        &self,
        taker: &IssuerId,
        from_amount: u128,
        executed: u128,
        now: u64,
    ) -> Result<u128, ConvertError> {
        if now > self.expires {
            return Err(ConvertError::OfferExpired);
        }
        if !self.takers.admits(taker) {
            return Err(ConvertError::NotEligibleTaker);
        }
        if from_amount == 0 {
            return Err(ConvertError::ZeroAmount);
        }
        if from_amount > self.per_tx_cap {
            return Err(ConvertError::CapExceeded);
        }
        match executed.checked_add(from_amount) {
            Some(total) if total <= self.total_cap => {}
            _ => return Err(ConvertError::CapExceeded),
        }
        match self.rate.apply(from_amount) {
            None => Err(ConvertError::RateOverflow),
            Some(0) => Err(ConvertError::ZeroAmount),
            Some(to_amount) => Ok(to_amount),
        }
    }
}

/// Spec §5 steps 1–2: the cited offer version must exist in the offerer's
/// chain and must not be superseded by a later offer there.
///
/// `offers` are the offerer's offers at the frontier the executor read, each
/// with its event ID. Pass only that offerer's offers: supersession is
/// scoped to one author.
pub fn check_offer_frontier<'a>(
    cited: &Hash,
    offers: impl IntoIterator<Item = (Hash, &'a TokenOffer)>,
) -> Result<&'a TokenOffer, ConvertError> {
    let offers: Vec<(Hash, &TokenOffer)> = offers.into_iter().collect();
    let Some(&(_, offer)) = offers.iter().find(|(id, _)| id == cited) else {
        return Err(ConvertError::OfferNotFound);
    };
    let superseded = offers.iter().any(|(id, other)| {
        id != cited
            && other.supersedes.as_ref() == Some(cited)
            && other.from == offer.from
            && other.to == offer.to
    });
    if superseded {
        return Err(ConvertError::OfferSuperseded);
    }
    Ok(offer)
}

/// The record of an executed conversion (spec §1.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenConvertReceipt {
    /// Event ID of the specific offer version executed.
    pub offer: Hash,
    /// The party debited `from_amount` and credited `to_amount`.
    #[serde(with = "key_bytes")]
    pub taker: IssuerId,
    /// The taker-signed intent this execution rests on (for graph-native
    /// swaps, the swap agreement).
    pub taker_intent: Hash,
    /// The offerer's chain head the executor verified at execution time.
    pub offerer_frontier: Hash,
    /// Debited from the taker.
    pub from_amount: u128,
    /// Credited to the taker, after rounding.
    pub to_amount: u128,
    /// The separate spread leg, 0 if none.
    pub spread_amount: u128,
    /// Event ID of the `from` leg (or its anchored stamp).
    pub leg_a: Hash,
    /// Event ID of the `to` leg (or its anchored stamp).
    pub leg_b: Hash,
    /// The conversion ID shared by both legs.
    pub conversion: Hash,
}

impl TokenConvertReceipt {
    /// Check the amounts the wire format requires.
    pub fn validate(&self) -> Result<(), OfferError> {
        if self.from_amount == 0 || self.to_amount == 0 {
            return Err(OfferError::ZeroAmount);
        }
        Ok(())
    }

    /// Canonical CBOR body.
    pub fn body(&self) -> Result<Vec<u8>, OfferError> {
        self.validate()?;
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body and validate it.
    pub fn from_body(bytes: &[u8]) -> Result<Self, OfferError> {
        let receipt: Self = decode_body(bytes)?;
        receipt.validate()?;
        Ok(receipt)
    }

    /// Whether the receipt's amounts fit the offer it cites: within the
    /// per-execution cap, and never more for the taker than the floor of the
    /// exact rate (spec §5 steps 3–4).
    pub fn fits_offer(&self, offer: &TokenOffer) -> Result<(), ConvertError> {
        if self.from_amount > offer.per_tx_cap {
            return Err(ConvertError::CapExceeded);
        }
        match offer.rate.apply(self.from_amount) {
            None => Err(ConvertError::RateOverflow),
            Some(floor) if self.to_amount > floor => Err(ConvertError::AboveRate),
            Some(_) => Ok(()),
        }
    }
}

/// Why an offer or receipt body is invalid.
#[derive(Debug, thiserror::Error)]
pub enum OfferError {
    /// Invalid or non-canonical body.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// Signing or chain validation failed.
    #[error(transparent)]
    Token(#[from] TokenError),
    /// A rate's denominator is zero.
    #[error("rate denominator is zero")]
    ZeroDenominator,
    /// A zero rate can never produce a positive destination leg.
    #[error("rate is zero")]
    ZeroRate,
    /// Rates are stored gcd-reduced so equal rates encode identically.
    #[error("rate is not in lowest terms")]
    RateNotReduced,
    /// An offer converts between two different currencies.
    #[error("offer names the same currency on both sides")]
    SamePair,
    /// A taker list must name someone; use `public` for anyone.
    #[error("offer taker list is empty")]
    NoTakers,
    /// A taker list names each key once.
    #[error("offer taker list repeats a key")]
    DuplicateTaker,
    /// Receipt amounts are positive.
    #[error("conversion amount must be positive")]
    ZeroAmount,
}

/// Why a conversion cannot execute (spec §4 `convert` errors).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConvertError {
    /// The cited offer is not in the offerer's chain at the frontier read.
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
    RateOverflow,
    /// A receipt credits the taker more than the floor of the exact rate.
    #[error("receipt credits more than the offer's rate allows")]
    AboveRate,
}

/// Sign a rate offer on the offerer's chain.
pub fn sign_offer(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    offer: &TokenOffer,
    after: Vec<Hash>,
) -> Result<Event, OfferError> {
    let body = offer.body()?;
    Ok(sign_body(key, seq_num, backlink, &body, OFFER_KIND, after)?)
}

/// Sign a conversion receipt on the executor's chain. It moves no funds by itself.
pub fn sign_convert_receipt(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    receipt: &TokenConvertReceipt,
    after: Vec<Hash>,
) -> Result<Event, OfferError> {
    let body = receipt.body()?;
    Ok(sign_body(
        key,
        seq_num,
        backlink,
        &body,
        CONVERT_RECEIPT_KIND,
        after,
    )?)
}

const fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// The full 256-bit product of two `u128`s as `(high, low)`.
const fn widening_mul(a: u128, b: u128) -> (u128, u128) {
    const LOW: u128 = u64::MAX as u128;
    let (a1, a0) = (a >> 64, a & LOW);
    let (b1, b0) = (b >> 64, b & LOW);
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;
    let mid = (p00 >> 64) + (p01 & LOW) + (p10 & LOW);
    let low = (p00 & LOW) | (mid << 64);
    let high = p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64);
    (high, low)
}

/// `floor(a × b / d)` without intermediate overflow; `None` when the quotient
/// does not fit in `u128` or `d` is zero.
const fn mul_div_floor(a: u128, b: u128, d: u128) -> Option<u128> {
    if d == 0 {
        return None;
    }
    let (high, low) = widening_mul(a, b);
    if high >= d {
        return None;
    }
    let mut remainder = high;
    let mut quotient = 0u128;
    let mut bit = 128;
    while bit > 0 {
        bit -= 1;
        let carry = remainder >> 127;
        remainder = (remainder << 1) | ((low >> bit) & 1);
        quotient <<= 1;
        if carry == 1 || remainder >= d {
            remainder = remainder.wrapping_sub(d);
            quotient |= 1;
        }
    }
    Some(quotient)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::currency::issuer_id;

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    fn offer(rate: Rate, takers: OfferTakers) -> TokenOffer {
        TokenOffer {
            from: Hash::digest(b"gold"),
            to: Hash::digest(b"silver"),
            rate,
            per_tx_cap: 1_000,
            total_cap: 5_000,
            expires: 2_000_000_000,
            takers,
            supersedes: None,
        }
    }

    fn receipt(offer_id: Hash, from_amount: u128, to_amount: u128) -> TokenConvertReceipt {
        TokenConvertReceipt {
            offer: offer_id,
            taker: issuer_id(&key(2)),
            taker_intent: Hash::digest(b"agreement"),
            offerer_frontier: Hash::digest(b"frontier"),
            from_amount,
            to_amount,
            spread_amount: 0,
            leg_a: Hash::digest(b"leg a"),
            leg_b: Hash::digest(b"leg b"),
            conversion: Hash::digest(b"conversion"),
        }
    }

    #[test]
    fn rates_reduce_and_refuse_unreduced_or_zero_forms() {
        assert_eq!(Rate::new(2, 4).unwrap(), Rate { num: 1, den: 2 });
        assert_eq!(
            Rate::new(8123, 10_000).unwrap(),
            Rate {
                num: 8123,
                den: 10_000
            }
        );
        assert!(matches!(Rate::new(1, 0), Err(OfferError::ZeroDenominator)));
        assert!(matches!(Rate::new(0, 3), Err(OfferError::ZeroRate)));
        assert!(matches!(
            Rate { num: 2, den: 4 }.validate(),
            Err(OfferError::RateNotReduced)
        ));

        let unreduced = offer(Rate { num: 2, den: 4 }, OfferTakers::Public);
        let bytes = canonical_body(&unreduced).unwrap();
        assert!(matches!(
            TokenOffer::from_body(&bytes),
            Err(OfferError::RateNotReduced)
        ));
    }

    #[test]
    fn rate_applies_the_floor_without_overflow() {
        let half = Rate::new(1, 2).unwrap();
        assert_eq!(half.apply(1), Some(0));
        assert_eq!(half.apply(7), Some(3));
        assert_eq!(Rate::new(1, 1).unwrap().apply(u128::MAX), Some(u128::MAX));
        assert_eq!(Rate::new(2, 1).unwrap().apply(u128::MAX), None);
        assert_eq!(
            Rate::new(3, 4).unwrap().apply(u128::MAX),
            Some(u128::MAX / 4 * 3 + (u128::MAX % 4) * 3 / 4)
        );
        let big = Rate::new(u128::MAX, u128::MAX - 1).unwrap();
        assert_eq!(big.apply(u128::MAX - 1), Some(u128::MAX));
    }

    proptest! {
        #[test]
        fn mul_div_matches_direct_arithmetic(a in 0u64.., b in 0u64.., d in 1u64..) {
            let (a, b, d) = (u128::from(a), u128::from(b), u128::from(d));
            prop_assert_eq!(mul_div_floor(a, b, d), Some(a * b / d));
        }
    }

    #[test]
    fn offers_round_trip_in_both_taker_shapes() {
        for takers in [
            OfferTakers::Public,
            OfferTakers::Keys(vec![issuer_id(&key(2)), issuer_id(&key(3))]),
        ] {
            let mut value = offer(Rate::new(3, 2).unwrap(), takers);
            value.supersedes = Some(Hash::digest(b"older"));
            let decoded = TokenOffer::from_body(&value.body().unwrap()).unwrap();
            assert_eq!(decoded, value);
        }
    }

    #[test]
    fn offer_bodies_are_closed_and_validated() {
        let mut same_pair = offer(Rate::new(1, 1).unwrap(), OfferTakers::Public);
        same_pair.to = same_pair.from;
        assert!(matches!(same_pair.body(), Err(OfferError::SamePair)));

        let empty = offer(Rate::new(1, 1).unwrap(), OfferTakers::Keys(vec![]));
        assert!(matches!(empty.body(), Err(OfferError::NoTakers)));

        let twice = offer(
            Rate::new(1, 1).unwrap(),
            OfferTakers::Keys(vec![issuer_id(&key(2)), issuer_id(&key(2))]),
        );
        assert!(matches!(twice.body(), Err(OfferError::DuplicateTaker)));

        let valid = offer(Rate::new(1, 1).unwrap(), OfferTakers::Public);
        let mut value: serde_json::Value =
            serde_json::from_slice(&serde_json::to_vec(&valid).unwrap()).unwrap();
        value["unexpected"] = serde_json::json!(true);
        assert!(matches!(
            TokenOffer::from_body(&canonical_body(&value).unwrap()),
            Err(OfferError::Body(BodyError::Schema(_)))
        ));
    }

    #[test]
    fn quote_runs_the_step_two_and_three_checks() {
        let taker = issuer_id(&key(2));
        let stranger = issuer_id(&key(4));
        let public = offer(Rate::new(1, 2).unwrap(), OfferTakers::Public);
        let now = 1_900_000_000;

        assert_eq!(public.quote(&taker, 7, 0, now), Ok(3));
        assert_eq!(
            public.quote(&taker, 1, 0, now),
            Err(ConvertError::ZeroAmount)
        );
        assert_eq!(
            public.quote(&taker, 0, 0, now),
            Err(ConvertError::ZeroAmount)
        );
        assert_eq!(
            public.quote(&taker, 1_001, 0, now),
            Err(ConvertError::CapExceeded)
        );
        assert_eq!(public.quote(&taker, 1_000, 4_000, now), Ok(500));
        assert_eq!(
            public.quote(&taker, 1_000, 4_001, now),
            Err(ConvertError::CapExceeded)
        );
        assert_eq!(
            public.quote(&taker, 10, u128::MAX, now),
            Err(ConvertError::CapExceeded)
        );
        assert_eq!(public.quote(&taker, 10, 0, public.expires), Ok(5));
        assert_eq!(
            public.quote(&taker, 10, 0, public.expires + 1),
            Err(ConvertError::OfferExpired)
        );

        let listed = offer(Rate::new(1, 2).unwrap(), OfferTakers::Keys(vec![taker]));
        assert_eq!(listed.quote(&taker, 10, 0, now), Ok(5));
        assert_eq!(
            listed.quote(&stranger, 10, 0, now),
            Err(ConvertError::NotEligibleTaker)
        );
    }

    #[test]
    fn frontier_check_refuses_missing_and_superseded_versions() {
        let first = offer(Rate::new(1, 2).unwrap(), OfferTakers::Public);
        let first_id = Hash::digest(b"first");
        let mut second = offer(Rate::new(2, 3).unwrap(), OfferTakers::Public);
        second.supersedes = Some(first_id);
        let second_id = Hash::digest(b"second");
        let mut other_pair = offer(Rate::new(1, 1).unwrap(), OfferTakers::Public);
        other_pair.to = Hash::digest(b"copper");
        other_pair.supersedes = Some(second_id);

        let chain = [
            (first_id, &first),
            (second_id, &second),
            (Hash::digest(b"third"), &other_pair),
        ];
        assert_eq!(
            check_offer_frontier(&first_id, chain),
            Err(ConvertError::OfferSuperseded)
        );
        assert_eq!(check_offer_frontier(&second_id, chain), Ok(&second));
        assert_eq!(
            check_offer_frontier(&Hash::digest(b"missing"), chain),
            Err(ConvertError::OfferNotFound)
        );
    }

    #[test]
    fn receipts_round_trip_and_never_credit_above_the_rate() {
        let value = offer(Rate::new(1, 2).unwrap(), OfferTakers::Public);
        let offer_id = Hash::digest(b"offer");
        let good = receipt(offer_id, 7, 3);
        assert_eq!(
            TokenConvertReceipt::from_body(&good.body().unwrap()).unwrap(),
            good
        );
        assert_eq!(good.fits_offer(&value), Ok(()));
        assert_eq!(
            receipt(offer_id, 7, 4).fits_offer(&value),
            Err(ConvertError::AboveRate)
        );
        assert_eq!(
            receipt(offer_id, 1_001, 500).fits_offer(&value),
            Err(ConvertError::CapExceeded)
        );
        assert!(matches!(
            receipt(offer_id, 7, 0).body(),
            Err(OfferError::ZeroAmount)
        ));
    }

    #[test]
    fn signed_offers_and_receipts_carry_their_kinds() {
        let value = offer(Rate::new(1, 2).unwrap(), OfferTakers::Public);
        let event = sign_offer(&key(1), 0, None, &value, vec![]).unwrap();
        assert_eq!(event.header.extensions.kind, OFFER_KIND);
        assert_eq!(
            event.header.payload_hash,
            Some(Hash::digest(&value.body().unwrap()))
        );

        let record = receipt(event.id, 7, 3);
        let receipt_event = sign_convert_receipt(&key(2), 0, None, &record, vec![]).unwrap();
        assert_eq!(receipt_event.header.extensions.kind, CONVERT_RECEIPT_KIND);
        assert_eq!(
            receipt_event.header.payload_hash,
            Some(Hash::digest(&record.body().unwrap()))
        );
    }
}
