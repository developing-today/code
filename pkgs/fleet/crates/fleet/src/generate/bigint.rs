//! Exact integer helpers for entropy and password counting.

use super::{EntropyError, EntropySource};

/// A minimal exact unsigned big integer: just the operations the
/// completion counter and the uniform draw need. Little-endian
/// limbs, no trailing zero limbs; zero is the empty vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BigUint {
    limbs: Vec<u64>,
}

impl BigUint {
    pub(super) fn zero() -> Self {
        BigUint { limbs: Vec::new() }
    }

    pub(super) fn one() -> Self {
        BigUint { limbs: vec![1] }
    }

    pub(super) fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    pub(super) fn trimmed(mut limbs: Vec<u64>) -> Self {
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        BigUint { limbs }
    }

    pub(super) fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => 64 * (self.limbs.len() - 1) + (64 - top.leading_zeros() as usize),
        }
    }

    pub(super) fn cmp_mag(&self, other: &BigUint) -> std::cmp::Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            if self.limbs[i] != other.limbs[i] {
                return self.limbs[i].cmp(&other.limbs[i]);
            }
        }
        std::cmp::Ordering::Equal
    }

    pub(super) fn add(&self, other: &BigUint) -> BigUint {
        let mut limbs = Vec::with_capacity(self.limbs.len().max(other.limbs.len()) + 1);
        let mut carry = 0u128;
        for i in 0..self.limbs.len().max(other.limbs.len()) {
            let sum = carry
                + *self.limbs.get(i).unwrap_or(&0) as u128
                + *other.limbs.get(i).unwrap_or(&0) as u128;
            limbs.push(sum as u64);
            carry = sum >> 64;
        }
        if carry > 0 {
            limbs.push(carry as u64);
        }
        BigUint::trimmed(limbs)
    }

    /// `self - other`; the caller guarantees `self >= other`.
    pub(super) fn sub(&self, other: &BigUint) -> BigUint {
        let mut limbs = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0u64;
        for i in 0..self.limbs.len() {
            let (d, b1) = self.limbs[i].overflowing_sub(*other.limbs.get(i).unwrap_or(&0));
            let (d, b2) = d.overflowing_sub(borrow);
            limbs.push(d);
            borrow = (b1 || b2) as u64;
        }
        debug_assert_eq!(borrow, 0, "subtraction underflow");
        BigUint::trimmed(limbs)
    }

    pub(super) fn mul_small(&self, m: u64) -> BigUint {
        if m == 0 || self.is_zero() {
            return BigUint::zero();
        }
        let mut limbs = Vec::with_capacity(self.limbs.len() + 1);
        let mut carry = 0u128;
        for &limb in &self.limbs {
            let prod = limb as u128 * m as u128 + carry;
            limbs.push(prod as u64);
            carry = prod >> 64;
        }
        if carry > 0 {
            limbs.push(carry as u64);
        }
        BigUint::trimmed(limbs)
    }

    /// Full multiplication (schoolbook over a u128 accumulator).
    pub(super) fn mul_big(&self, other: &BigUint) -> BigUint {
        if self.is_zero() || other.is_zero() {
            return BigUint::zero();
        }
        let mut acc = vec![0u128; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            for (j, &b) in other.limbs.iter().enumerate() {
                acc[i + j] += a as u128 * b as u128;
            }
        }
        let mut limbs = Vec::with_capacity(acc.len() + 1);
        let mut carry = 0u128;
        for v in acc {
            let cur = v + carry;
            limbs.push(cur as u64);
            carry = cur >> 64;
        }
        if carry > 0 {
            limbs.push(carry as u64);
        }
        BigUint::trimmed(limbs)
    }

    /// `base^exp`, with `0^0 == 1` (the counting convention).
    pub(super) fn pow_small(base: u64, exp: usize) -> BigUint {
        let mut result = BigUint::one();
        for _ in 0..exp {
            result = result.mul_small(base);
        }
        result
    }

    /// Divide by a small divisor, returning (quotient, remainder).
    pub(super) fn div_small(&self, d: u64) -> (BigUint, u64) {
        let mut limbs = vec![0u64; self.limbs.len()];
        let mut rem = 0u128;
        for i in (0..self.limbs.len()).rev() {
            let cur = (rem << 64) | self.limbs[i] as u128;
            limbs[i] = (cur / d as u128) as u64;
            rem = cur % d as u128;
        }
        (BigUint::trimmed(limbs), rem as u64)
    }

    pub(super) fn to_decimal(&self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let mut chunks = Vec::new();
        let mut cur = self.clone();
        while !cur.is_zero() {
            let (q, r) = cur.div_small(10_000_000_000_000_000_000);
            chunks.push(r);
            cur = q;
        }
        let mut out = chunks.last().unwrap().to_string();
        for chunk in chunks.iter().rev().skip(1) {
            out.push_str(&format!("{chunk:019}"));
        }
        out
    }

    /// Approximate base-2 logarithm from the top 53 bits:
    /// `log2(v) = shift + log2(v >> shift)` with the shifted value
    /// kept to 53 bits, exact to float precision.
    pub(super) fn log2_approx(&self) -> f64 {
        if self.is_zero() {
            return f64::NEG_INFINITY;
        }
        let bits = self.bit_len();
        let keep = bits.min(53);
        let shift = bits - keep;
        let limb_idx = shift / 64;
        let bit_off = shift % 64;
        let mut top = self.limbs.get(limb_idx).copied().unwrap_or(0) >> bit_off;
        if bit_off > 0 {
            top |= self.limbs.get(limb_idx + 1).copied().unwrap_or(0) << (64 - bit_off);
        }
        top &= (1u64 << keep) - 1;
        shift as f64 + (top as f64).log2()
    }

    /// Draw a value uniform in `[0, self)` from `entropy`, by
    /// rejection: draw `bit_len` bits, mask the excess, retry while
    /// the value is out of range (acceptance probability > 1/2).
    pub(super) fn draw_below(
        &self,
        entropy: &mut dyn EntropySource,
    ) -> Result<BigUint, EntropyError> {
        debug_assert!(!self.is_zero());
        let bits = self.bit_len();
        let nbytes = bits.div_ceil(8);
        let excess = nbytes * 8 - bits;
        let mut buf = vec![0u8; nbytes];
        loop {
            entropy.fill(&mut buf)?;
            if excess > 0 {
                buf[0] &= 0xff >> excess;
            }
            let mut limbs = vec![0u64; nbytes.div_ceil(8)];
            for (i, &b) in buf.iter().enumerate() {
                let bit = (nbytes - 1 - i) * 8;
                limbs[bit / 64] |= (b as u64) << (bit % 64);
            }
            let value = BigUint::trimmed(limbs);
            if value.cmp_mag(self) == std::cmp::Ordering::Less {
                return Ok(value);
            }
        }
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp_mag(other))
    }
}

impl PartialEq<u64> for BigUint {
    fn eq(&self, other: &u64) -> bool {
        match self.limbs.len() {
            0 => *other == 0,
            1 => self.limbs[0] == *other,
            _ => false,
        }
    }
}

/// A signed accumulator over [`BigUint`] magnitudes, for
/// inclusion–exclusion sums.
pub(super) struct SignedBig {
    negative: bool,
    mag: BigUint,
}

impl SignedBig {
    pub(super) fn zero() -> Self {
        SignedBig {
            negative: false,
            mag: BigUint::zero(),
        }
    }

    pub(super) fn add(&mut self, term: &BigUint) {
        self.add_signed(false, term);
    }

    pub(super) fn sub(&mut self, term: &BigUint) {
        self.add_signed(true, term);
    }

    pub(super) fn add_signed(&mut self, negative: bool, term: &BigUint) {
        if term.is_zero() {
            return;
        }
        if self.mag.is_zero() {
            self.negative = negative;
            self.mag = term.clone();
            return;
        }
        if self.negative == negative {
            self.mag = self.mag.add(term);
            return;
        }
        match self.mag.cmp_mag(term) {
            std::cmp::Ordering::Greater => self.mag = self.mag.sub(term),
            std::cmp::Ordering::Less => {
                self.mag = term.sub(&self.mag);
                self.negative = negative;
            }
            std::cmp::Ordering::Equal => {
                self.mag = BigUint::zero();
                self.negative = false;
            }
        }
    }

    pub(super) fn into_big(self) -> BigUint {
        debug_assert!(!self.negative || self.mag.is_zero(), "count went negative");
        self.mag
    }
}
