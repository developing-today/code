//! Graph token rate offers and conversion receipts (#2803; format spec
//! `doc/2026-10-30T13-25-00Z_design_graph_token_formats_snapshot_anchoring.md`
//! §1.5, §1.6 and §5 step 3).
//!
//! This module fixes the two closed wire bodies and the exact output
//! arithmetic. It does not execute conversions: frontier freshness, cap
//! reservations, the bilateral swap agreement and recovery (§5 steps 2, 5
//! and 6) belong to an executor, and the fold does not read these kinds.

use std::fmt;

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::chain::Event;
use crate::conversion::{ConvertError, convert_amount};
use crate::currency::IssuerId;
use crate::currency::graph::{TokenError, canonical_body, decode_body, key_bytes, sign_body};

/// Event kind carrying a one-direction rate offer.
pub const OFFER_KIND: &str = "token.offer";
/// Event kind carrying the record of an executed conversion.
pub const CONVERT_RECEIPT_KIND: &str = "token.convert_receipt";

/// An exact rate: destination minor units per source minor unit (§0, §1.5).
///
/// Both terms are positive and the pair is stored gcd-reduced, so equal
/// rates always encode identically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    /// Numerator.
    pub num: u128,
    /// Denominator.
    pub den: u128,
}

impl Rate {
    /// The reduced form of `num / den`.
    ///
    /// # Errors
    ///
    /// [`OfferError::ZeroRate`] when either term is zero.
    pub const fn reduced(num: u128, den: u128) -> Result<Self, OfferError> {
        if num == 0 || den == 0 {
            return Err(OfferError::ZeroRate);
        }
        let divisor = gcd(num, den);
        Ok(Self {
            num: num / divisor,
            den: den / divisor,
        })
    }

    const fn validate(self) -> Result<(), OfferError> {
        if self.num == 0 || self.den == 0 {
            return Err(OfferError::ZeroRate);
        }
        if gcd(self.num, self.den) != 1 {
            return Err(OfferError::RateNotReduced);
        }
        Ok(())
    }
}

const fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// Who may take an offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Takers {
    /// Anyone.
    Public,
    /// Only these keys, non-empty and in strictly ascending byte order so the
    /// encoding is canonical.
    Only(Vec<IssuerId>),
}

impl Takers {
    /// Whether `taker` is eligible.
    #[must_use]
    pub fn allows(&self, taker: &IssuerId) -> bool {
        match self {
            Self::Public => true,
            Self::Only(keys) => keys.binary_search(taker).is_ok(),
        }
    }

    fn validate(&self) -> Result<(), OfferError> {
        match self {
            Self::Only(keys) if keys.is_empty() => Err(OfferError::NoTakers),
            Self::Only(keys) if keys.windows(2).any(|pair| pair[0] >= pair[1]) => {
                Err(OfferError::TakersNotAscending)
            }
            Self::Public | Self::Only(_) => Ok(()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct KeyWire(#[serde(with = "key_bytes")] IssuerId);

impl Serialize for Takers {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Public => serializer.serialize_str("public"),
            Self::Only(keys) => {
                let mut seq = serializer.serialize_seq(Some(keys.len()))?;
                for key in keys {
                    seq.serialize_element(&KeyWire(*key))?;
                }
                seq.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Takers {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TakersVisitor;

        impl<'de> Visitor<'de> for TakersVisitor {
            type Value = Takers;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("\"public\" or a list of 32-byte keys")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                if value == "public" {
                    Ok(Takers::Public)
                } else {
                    Err(E::custom(format!("unknown takers value {value:?}")))
                }
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut keys = Vec::new();
                while let Some(KeyWire(key)) = seq.next_element()? {
                    keys.push(key);
                }
                Ok(Takers::Only(keys))
            }
        }

        deserializer.deserialize_any(TakersVisitor)
    }
}

/// A one-direction rate offer, signed by the offerer (§1.5).
///
/// It is revoked only by a later offer that names it in `supersedes`; a
/// zero `total_cap` is the idiom for a superseding offer that allows nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenOffer {
    /// Compact ID of the currency given by the taker.
    pub from: Hash,
    /// Compact ID of the currency the taker receives.
    pub to: Hash,
    /// Destination minor units per source minor unit, no scale adjustment.
    pub rate: Rate,
    /// Largest `from` amount per execution.
    pub per_tx_cap: u128,
    /// Largest cumulative `from` amount across executions.
    pub total_cap: u128,
    /// Unix seconds (UTC) after which executions are refused; an executor
    /// check, never a fold input.
    pub expires: u64,
    /// Eligible takers.
    pub takers: Takers,
    /// The earlier offer by the same offerer for the same pair this replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<Hash>,
}

impl TokenOffer {
    /// Canonical CBOR body.
    ///
    /// # Errors
    ///
    /// [`TokenError::Offer`] for an invalid offer, or a body error.
    pub fn body(&self) -> Result<Vec<u8>, TokenError> {
        self.validate()?;
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body and validate it.
    ///
    /// # Errors
    ///
    /// A body error, or [`TokenError::Offer`] for an invalid offer.
    pub fn from_body(bytes: &[u8]) -> Result<Self, TokenError> {
        let offer: Self = decode_body(bytes)?;
        offer.validate()?;
        Ok(offer)
    }

    /// The destination amount for `from_amount` (§5 step 3):
    /// `floor(from_amount × num / den)` in minor units, rounded in the
    /// offerer's favour.
    ///
    /// # Errors
    ///
    /// [`TokenError::ZeroAmount`] for a zero input or a result that floors to
    /// zero (the zero-output rejection), and [`TokenError::AmountOverflow`]
    /// when the result does not fit a `u128`.
    pub fn output(&self, from_amount: u128) -> Result<u128, TokenError> {
        if from_amount == 0 {
            return Err(TokenError::ZeroAmount);
        }
        convert_amount(from_amount, self.rate.num, self.rate.den, 0, 0).map_err(|error| match error
        {
            ConvertError::Overflow => TokenError::AmountOverflow,
            _ => TokenError::ZeroAmount,
        })
    }

    fn validate(&self) -> Result<(), OfferError> {
        if self.from == self.to {
            return Err(OfferError::SamePair);
        }
        self.rate.validate()?;
        self.takers.validate()
    }
}

/// The record of an executed conversion (§1.6).
///
/// For a graph-native swap the two legs are ordinary transfers that the fold
/// already counts; the receipt is their record, never a third movement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenConvertReceipt {
    /// Event ID of the exact offer version executed.
    pub offer: Hash,
    /// The party debited `from_amount` and credited `to_amount`.
    #[serde(with = "key_bytes")]
    pub taker: IssuerId,
    /// The taker-signed intent (anchored) or swap agreement (graph-native).
    pub taker_intent: Hash,
    /// The offerer's chain head verified at execution time.
    pub offerer_frontier: Hash,
    /// Debited from the taker in the `from` currency.
    pub from_amount: u128,
    /// Credited to the taker in the `to` currency, after rounding.
    pub to_amount: u128,
    /// The explicit spread leg in the `to` currency; zero if none.
    pub spread_amount: u128,
    /// The `from`-leg transfer (graph) or its ledger stamp (anchored).
    pub leg_a: Hash,
    /// The `to`-leg transfer (graph) or its ledger stamp (anchored).
    pub leg_b: Hash,
    /// The conversion ID shared by the legs.
    pub conversion: Hash,
}

impl TokenConvertReceipt {
    /// Canonical CBOR body.
    ///
    /// # Errors
    ///
    /// [`TokenError::ZeroAmount`] for a zero `from_amount` or `to_amount`,
    /// [`TokenError::Offer`] when the two legs are the same object, or a body
    /// error.
    pub fn body(&self) -> Result<Vec<u8>, TokenError> {
        self.validate()?;
        Ok(canonical_body(self)?)
    }

    /// Decode a strict canonical-CBOR body and validate it.
    ///
    /// # Errors
    ///
    /// A body error, or the validation errors of [`Self::body`].
    pub fn from_body(bytes: &[u8]) -> Result<Self, TokenError> {
        let receipt: Self = decode_body(bytes)?;
        receipt.validate()?;
        Ok(receipt)
    }

    /// Whether the receipt's amounts are exactly what `offer` yields for its
    /// `from_amount` (§5 step 3); a receipt that disagrees is invalid on its
    /// face.
    #[must_use]
    pub fn matches_offer(&self, offer: &TokenOffer) -> bool {
        offer
            .output(self.from_amount)
            .ok()
            .and_then(|gross| gross.checked_sub(self.spread_amount))
            .is_some_and(|net| net == self.to_amount)
    }

    fn validate(&self) -> Result<(), TokenError> {
        if self.from_amount == 0 || self.to_amount == 0 {
            return Err(TokenError::ZeroAmount);
        }
        if self.leg_a == self.leg_b {
            return Err(OfferError::SameLegs.into());
        }
        Ok(())
    }
}

/// Why an offer or conversion receipt is invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OfferError {
    /// An offer must convert between two different currencies.
    #[error("offer converts a currency into itself")]
    SamePair,
    /// Both rate terms must be positive.
    #[error("offer rate has a zero term")]
    ZeroRate,
    /// Rates are stored gcd-reduced so equal rates encode identically.
    #[error("offer rate is not gcd-reduced")]
    RateNotReduced,
    /// A taker list must name at least one key.
    #[error("offer taker list is empty")]
    NoTakers,
    /// A taker list must be strictly ascending, which also rules out repeats.
    #[error("offer taker list is not strictly ascending")]
    TakersNotAscending,
    /// A conversion's two legs must be distinct objects.
    #[error("conversion receipt names the same leg twice")]
    SameLegs,
    /// A swap agreement needs two distinct parties.
    #[error("swap agreement names the same party on both sides")]
    SelfSwap,
    /// Only the offerer or the taker may sign a swap agreement.
    #[error("signer is not a party to the swap agreement")]
    NotAParty,
}

/// Sign a rate offer. Signing does not check the offerer's balance.
///
/// # Errors
///
/// The validation errors of [`TokenOffer::body`] and chain signing errors.
pub fn sign_offer(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    offer: &TokenOffer,
    after: Vec<Hash>,
) -> Result<Event, TokenError> {
    let body = offer.body()?;
    sign_body(key, seq_num, backlink, &body, OFFER_KIND, after)
}

/// Sign a conversion receipt. It records an execution and moves no funds.
///
/// # Errors
///
/// The validation errors of [`TokenConvertReceipt::body`] and chain signing
/// errors.
pub fn sign_convert_receipt(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    receipt: &TokenConvertReceipt,
    after: Vec<Hash>,
) -> Result<Event, TokenError> {
    let body = receipt.body()?;
    sign_body(key, seq_num, backlink, &body, CONVERT_RECEIPT_KIND, after)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::currency::issuer_id;

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    fn offer() -> TokenOffer {
        TokenOffer {
            from: Hash::digest(b"from"),
            to: Hash::digest(b"to"),
            rate: Rate::reduced(16_246, 20_000).unwrap(),
            per_tx_cap: 1_000,
            total_cap: 10_000,
            expires: 1_800_000_000,
            takers: Takers::Public,
            supersedes: None,
        }
    }

    fn receipt() -> TokenConvertReceipt {
        TokenConvertReceipt {
            offer: Hash::digest(b"offer"),
            taker: issuer_id(&key(9)),
            taker_intent: Hash::digest(b"agreement"),
            offerer_frontier: Hash::digest(b"head"),
            from_amount: 100,
            to_amount: 81,
            spread_amount: 0,
            leg_a: Hash::digest(b"leg a"),
            leg_b: Hash::digest(b"leg b"),
            conversion: Hash::digest(b"conversion"),
        }
    }

    #[test]
    fn rates_reduce_and_only_reduced_rates_validate() {
        assert_eq!(
            Rate::reduced(16_246, 20_000).unwrap(),
            Rate {
                num: 8_123,
                den: 10_000
            }
        );
        assert_eq!(Rate::reduced(0, 3), Err(OfferError::ZeroRate));
        assert_eq!(Rate::reduced(3, 0), Err(OfferError::ZeroRate));

        let mut unreduced = offer();
        unreduced.rate = Rate { num: 2, den: 4 };
        assert!(matches!(
            unreduced.body(),
            Err(TokenError::Offer(OfferError::RateNotReduced))
        ));
    }

    #[test]
    fn offers_round_trip_and_refuse_bad_pairs_and_taker_lists() {
        let public = offer();
        assert_eq!(
            TokenOffer::from_body(&public.body().unwrap()).unwrap(),
            public
        );

        let mut keys = vec![issuer_id(&key(3)), issuer_id(&key(4))];
        keys.sort_unstable();
        let listed = TokenOffer {
            takers: Takers::Only(keys.clone()),
            supersedes: Some(Hash::digest(b"older offer")),
            ..offer()
        };
        let decoded = TokenOffer::from_body(&listed.body().unwrap()).unwrap();
        assert_eq!(decoded, listed);
        assert!(decoded.takers.allows(&keys[0]));
        assert!(!decoded.takers.allows(&issuer_id(&key(5))));
        assert!(Takers::Public.allows(&issuer_id(&key(5))));

        let same_pair = TokenOffer {
            to: offer().from,
            ..offer()
        };
        assert!(matches!(
            same_pair.body(),
            Err(TokenError::Offer(OfferError::SamePair))
        ));
        let empty = TokenOffer {
            takers: Takers::Only(vec![]),
            ..offer()
        };
        assert!(matches!(
            empty.body(),
            Err(TokenError::Offer(OfferError::NoTakers))
        ));
        keys.reverse();
        let unsorted = TokenOffer {
            takers: Takers::Only(keys),
            ..offer()
        };
        assert!(matches!(
            unsorted.body(),
            Err(TokenError::Offer(OfferError::TakersNotAscending))
        ));
    }

    #[test]
    fn output_floors_in_the_offerers_favour_and_rejects_zero() {
        let offer = offer();
        assert_eq!(offer.output(100).unwrap(), 81);
        assert_eq!(offer.output(10_000).unwrap(), 8_123);
        assert!(matches!(offer.output(0), Err(TokenError::ZeroAmount)));
        assert!(matches!(offer.output(1), Err(TokenError::ZeroAmount)));

        let huge = TokenOffer {
            rate: Rate::reduced(u128::MAX, 1).unwrap(),
            ..offer
        };
        assert!(matches!(huge.output(2), Err(TokenError::AmountOverflow)));
    }

    #[test]
    fn convert_receipts_round_trip_and_check_against_their_offer() {
        let receipt = receipt();
        assert_eq!(
            TokenConvertReceipt::from_body(&receipt.body().unwrap()).unwrap(),
            receipt
        );
        assert!(receipt.matches_offer(&offer()));

        let with_spread = TokenConvertReceipt {
            to_amount: 80,
            spread_amount: 1,
            ..receipt
        };
        assert!(with_spread.matches_offer(&offer()));
        let short = TokenConvertReceipt {
            to_amount: 80,
            ..receipt
        };
        assert!(!short.matches_offer(&offer()));

        let same_legs = TokenConvertReceipt {
            leg_b: receipt.leg_a,
            ..receipt
        };
        assert!(matches!(
            same_legs.body(),
            Err(TokenError::Offer(OfferError::SameLegs))
        ));
        let zero = TokenConvertReceipt {
            to_amount: 0,
            ..receipt
        };
        assert!(matches!(zero.body(), Err(TokenError::ZeroAmount)));
    }

    #[test]
    fn signing_stamps_the_kinds() {
        let offer_event = sign_offer(&key(7), 0, None, &offer(), vec![]).unwrap();
        assert_eq!(offer_event.header.extensions.kind, OFFER_KIND);
        let receipt_event = sign_convert_receipt(&key(9), 0, None, &receipt(), vec![]).unwrap();
        assert_eq!(receipt_event.header.extensions.kind, CONVERT_RECEIPT_KIND);
    }
}
