//! Bloom-filter tail hint for large holder announcements (#22340,
//! IDEA-0282).
//!
//! A v1 holder announcement carries an exact prefix of at most
//! [`crate::holders::HOLDER_ANNOUNCEMENT_CAP`] hashes and marks the rest
//! as truncated. `doc/2026-12-12_id-holder-bloom-tail/README.md` allows an
//! optional, negotiated hint for the tail. This module is that hint, with
//! the design's limits built in:
//!
//! - **A hint, never a record.** [`HolderBloom::may_hold`] answers "maybe"
//!   or "no". A "maybe" may only move a hash forward in the rendezvous
//!   queue ([`prioritize`]). Nothing here inserts into the provider table,
//!   removes a known holding or makes content unfetchable. Exact holdings
//!   still come from the prefix and the rendezvous query.
//! - **Ignorable.** [`HolderBloom::decode`] returns `None` for a missing,
//!   unsupported, oversized or malformed hint. An upgraded reader then
//!   makes exactly the query a v1 reader makes.
//! - **Bounded.** A hint is at most [`MAX_HINT_BYTES`], uses at most
//!   [`MAX_HASHES`] hash functions, and is sized from the classic estimate
//!   `m = -n ln p / (ln 2)^2` for its entry count and false-positive rate.
//! - **World-keyed.** Bit positions are derived with a key taken from the
//!   world, so one world's filter says nothing about another's. It is for
//!   public worlds only: a probabilistic summary is not a privacy boundary.

const HINT_VERSION: u8 = 1;
const KEY_CONTEXT: &str = "id/holder-bloom/v1";

/// Largest encoded hint, in bytes.
pub const MAX_HINT_BYTES: usize = 64 * 1024;
/// Most hash functions a hint may use.
pub const MAX_HASHES: u8 = 16;
/// Header bytes: version, hash count, and the bit length as u32.
pub const HEADER_BYTES: usize = 6;

/// A Bloom hint over one world's held hashes.
#[derive(Clone, PartialEq, Eq)]
pub struct HolderBloom {
    key: [u8; 32],
    hashes: u8,
    bits: Vec<u8>,
    bit_len: u32,
}

impl std::fmt::Debug for HolderBloom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HolderBloom")
            .field("hashes", &self.hashes)
            .field("bit_len", &self.bit_len)
            .finish_non_exhaustive()
    }
}

fn world_key(world: &str) -> [u8; 32] {
    blake3::derive_key(KEY_CONTEXT, world.as_bytes())
}

/// Bits and hash count for `entries` at false-positive rate
/// `1 / one_in`: `m = n log2(one_in) / ln 2`, `k = m / n * ln 2`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn sizing(entries: usize, one_in: u32) -> (u32, u8) {
    let entries = entries.max(1) as f64;
    let rate = 1.0 / f64::from(one_in.max(2));
    let ln2 = std::f64::consts::LN_2;
    let bits = (-entries * rate.ln() / (ln2 * ln2)).ceil().max(8.0);
    let max_bits = ((MAX_HINT_BYTES - HEADER_BYTES) * 8) as f64;
    let bits = bits.min(max_bits);
    let hashes = (bits / entries * ln2)
        .round()
        .clamp(1.0, f64::from(MAX_HASHES));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (bits as u32, hashes as u8)
}

impl HolderBloom {
    /// A hint for `world` over `held`, sized for a false-positive rate of
    /// about `1 / one_in`. A world too large for [`MAX_HINT_BYTES`] at
    /// that rate gets the largest hint allowed and a higher rate.
    #[must_use]
    pub fn build<'a>(
        world: &str,
        held: impl IntoIterator<Item = &'a [u8; 32]>,
        one_in: u32,
    ) -> Self {
        let held: Vec<&[u8; 32]> = held.into_iter().collect();
        let (bit_len, hashes) = sizing(held.len(), one_in);
        let mut bloom = Self {
            key: world_key(world),
            hashes,
            bits: vec![0; bit_len.div_ceil(8) as usize],
            bit_len,
        };
        for hash in held {
            let positions: Vec<usize> = bloom.positions(hash).collect();
            for position in positions {
                bloom.bits[position / 8] |= 1 << (position % 8);
            }
        }
        bloom
    }

    fn positions(&self, hash: &[u8; 32]) -> impl Iterator<Item = usize> + '_ {
        let digest = blake3::keyed_hash(&self.key, hash);
        let bytes = digest.as_bytes();
        let mut first = [0u8; 8];
        let mut second = [0u8; 8];
        first.copy_from_slice(&bytes[..8]);
        second.copy_from_slice(&bytes[8..16]);
        let h1 = u64::from_le_bytes(first);
        let h2 = u64::from_le_bytes(second) | 1;
        let bit_len = u64::from(self.bit_len);
        (0..u64::from(self.hashes)).map(move |i| {
            #[allow(clippy::cast_possible_truncation)]
            let position = (h1.wrapping_add(i.wrapping_mul(h2)) % bit_len) as usize;
            position
        })
    }

    /// Whether the holder may hold `hash`: `false` is certain, `true` is
    /// only a hint.
    #[must_use]
    pub fn may_hold(&self, hash: &[u8; 32]) -> bool {
        self.positions(hash)
            .all(|position| self.bits[position / 8] & (1 << (position % 8)) != 0)
    }

    /// The hint's wire form. The world is not carried: the reader already
    /// knows which world the announcement is for.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_BYTES + self.bits.len());
        out.push(HINT_VERSION);
        out.push(self.hashes);
        out.extend_from_slice(&self.bit_len.to_be_bytes());
        out.extend_from_slice(&self.bits);
        out
    }

    /// Reads a hint for `world`, or `None` when it is absent, from another
    /// version, too large or malformed. `None` means: make the exact query.
    #[must_use]
    pub fn decode(world: &str, bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER_BYTES || bytes.len() > MAX_HINT_BYTES {
            return None;
        }
        let [version, hashes, a, b, c, d, rest @ ..] = bytes else {
            return None;
        };
        if *version != HINT_VERSION || *hashes == 0 || *hashes > MAX_HASHES {
            return None;
        }
        let bit_len = u32::from_be_bytes([*a, *b, *c, *d]);
        if bit_len == 0 || rest.len() != bit_len.div_ceil(8) as usize {
            return None;
        }
        let spare = rest.len() * 8 - bit_len as usize;
        if spare > 0 && rest.last().is_some_and(|last| last >> (8 - spare) != 0) {
            return None;
        }
        Some(Self {
            key: world_key(world),
            hashes: *hashes,
            bits: rest.to_vec(),
            bit_len,
        })
    }
}

/// Orders `wanted` for rendezvous: hashes the hint says the holder may
/// hold come first, in their original order, then the rest. Every hash
/// stays in the list. With no hint, the order is unchanged.
#[must_use]
pub fn prioritize<'a>(wanted: &[&'a [u8; 32]], hint: Option<&HolderBloom>) -> Vec<&'a [u8; 32]> {
    let Some(hint) = hint else {
        return wanted.to_vec();
    };
    let (likely, rest): (Vec<&[u8; 32]>, Vec<&[u8; 32]>) =
        wanted.iter().partition(|hash| hint.may_hold(hash));
    likely.into_iter().chain(rest).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn hash(n: u32) -> [u8; 32] {
        *blake3::hash(&n.to_be_bytes()).as_bytes()
    }

    #[test]
    fn sizing_matches_the_design_estimates() {
        // 1% (1 in 100): about 1,199 / 5,991 / 11,982 bytes of bits.
        for (entries, bytes) in [(1_000, 1_199u32), (5_000, 5_991), (10_000, 11_982)] {
            let (bits, hashes) = sizing(entries, 100);
            assert!(bits.div_ceil(8).abs_diff(bytes) <= 1, "{entries}: {bits}");
            assert_eq!(hashes, 7);
        }
    }

    #[test]
    fn false_positive_rate_stays_near_target() {
        let held: Vec<[u8; 32]> = (0..5_000).map(hash).collect();
        let bloom = HolderBloom::build("public:atlas", held.iter(), 100);
        assert!(held.iter().all(|h| bloom.may_hold(h)));
        let false_positives = (100_000..120_000)
            .filter(|n| bloom.may_hold(&hash(*n)))
            .count();
        // Target 1%: 200 of 20,000, with headroom for chance.
        assert!(false_positives < 320, "{false_positives}");
    }

    #[test]
    fn hints_round_trip_and_are_world_keyed() {
        let held: Vec<[u8; 32]> = (0..300).map(hash).collect();
        let bloom = HolderBloom::build("public:atlas", held.iter(), 100);
        let wire = bloom.encode();
        assert_eq!(HolderBloom::decode("public:atlas", &wire).unwrap(), bloom);
        // The same bits read under another world answer differently.
        let elsewhere = HolderBloom::decode("public:other", &wire).unwrap();
        assert!(held.iter().filter(|h| elsewhere.may_hold(h)).count() < 50);
    }

    #[test]
    fn bad_hints_are_ignored() {
        let bloom = HolderBloom::build("w", [hash(1)].iter(), 100);
        let wire = bloom.encode();
        assert!(HolderBloom::decode("w", &[]).is_none());
        let mut version = wire.clone();
        version[0] = 2;
        assert!(HolderBloom::decode("w", &version).is_none());
        let mut too_many = wire.clone();
        too_many[1] = MAX_HASHES + 1;
        assert!(HolderBloom::decode("w", &too_many).is_none());
        assert!(HolderBloom::decode("w", &wire[..wire.len() - 1]).is_none());
        assert!(HolderBloom::decode("w", &vec![1; MAX_HINT_BYTES + 1]).is_none());
    }

    #[test]
    fn prioritize_keeps_every_hash() {
        let held: Vec<[u8; 32]> = (0..10).map(hash).collect();
        let bloom = HolderBloom::build("w", held.iter(), 1_000);
        let wanted_owned: Vec<[u8; 32]> = (5..15).map(hash).collect();
        let wanted: Vec<&[u8; 32]> = wanted_owned.iter().collect();
        let ordered = prioritize(&wanted, Some(&bloom));
        assert_eq!(ordered.len(), wanted.len());
        assert_eq!(&ordered[..5], &wanted[..5]);
        assert_eq!(prioritize(&wanted, None), wanted);
    }

    proptest! {
        #[test]
        fn no_false_negatives(seeds in prop::collection::btree_set(any::<u32>(), 0..400), one_in in 2u32..10_000) {
            let held: Vec<[u8; 32]> = seeds.iter().copied().map(hash).collect();
            let bloom = HolderBloom::build("w", held.iter(), one_in);
            prop_assert!(bloom.encode().len() <= MAX_HINT_BYTES);
            let read = HolderBloom::decode("w", &bloom.encode()).unwrap();
            for h in &held {
                prop_assert!(read.may_hold(h));
            }
        }
    }
}
