//! RFC 9562 UUIDv7 generation and validation (code#25383).
//!
//! UUIDv7 (§5.7) lays out a UUID as:
//!
//! ```text
//!  0                   1                   2                   3
//!  0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
//! +-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
//! |                           unix_ts_ms                          |
//! +-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
//! |          unix_ts_ms           |  ver  |       rand_a          |
//! +-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
//! |var|                        rand_b                             |
//! +-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
//! |                            rand_b                             |
//! +-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
//! ```
//!
//! * `unix_ts_ms` — 48-bit Unix epoch time in milliseconds.
//! * `ver` — the constant `0111` (7).
//! * `rand_a` — 12 bits; here a per-millisecond counter (§6.2,
//!   Method 1), so UUIDs minted inside one millisecond tick stay
//!   lexicographically monotonic in generation order.
//! * `var` — the constant `10` (§4.1).
//! * `rand_b` — 62 bits of randomness supplied by the caller.
//!
//! Monotonicity discipline (§6.2): the generator never emits a
//! UUID that compares less than or equal to the previous one.
//! Within one millisecond the `rand_a` counter increments; when
//! the 4,096-value counter space is exhausted the timestamp is
//! bumped to `last + 1` (a synthetic future millisecond) and the
//! counter restarts. A clock regression (caller supplies a
//! timestamp behind the last one used) is clamped to the last
//! timestamp, again incrementing the counter — ordering is a
//! property of the sequence, not of the wall clock.
//!
//! Predictability note (§6.2/§7): Method 1 makes `rand_a`
//! predictable by design; uniqueness and unguessability rest
//! entirely on `rand_b`, which the caller must draw from a CSPRNG
//! for any security-sensitive use. This module takes `rand_b` as
//! an argument so the generator itself stays deterministic and
//! exhaustively testable.

/// The largest legal `unix_ts_ms` value (48 bits).
pub const MAX_TIMESTAMP_MS: u64 = (1 << 48) - 1;
/// The largest legal `rand_a` counter value (12 bits).
pub const MAX_RAND_A: u16 = (1 << 12) - 1;
/// The largest legal `rand_b` value (62 bits).
pub const MAX_RAND_B: u64 = (1 << 62) - 1;

/// A 128-bit UUID, stored as its 16 octets in network order so
/// that the derived `Ord` is exactly the lexicographic ordering
/// RFC 9562 §6.2 relies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub [u8; 16]);

impl Uuid {
    /// The Nil UUID (§4.1): all bits zero.
    pub const NIL: Uuid = Uuid([0; 16]);
    /// The Max UUID (§4.2): all bits one. Every UUIDv7 compares
    /// strictly below it (its version nibble is `1111`, not `0111`).
    pub const MAX: Uuid = Uuid([0xff; 16]);

    /// Build a UUIDv7 from its fields (§5.7). Returns `None` when
    /// a field exceeds its bit width — truncating silently would
    /// corrupt the timestamp or the ordering guarantee.
    pub fn v7_from_parts(unix_ts_ms: u64, rand_a: u16, rand_b: u64) -> Option<Uuid> {
        if unix_ts_ms > MAX_TIMESTAMP_MS || rand_a > MAX_RAND_A || rand_b > MAX_RAND_B {
            return None;
        }
        let mut b = [0u8; 16];
        b[0..6].copy_from_slice(&unix_ts_ms.to_be_bytes()[2..8]);
        // version nibble 0111 followed by the high 4 bits of rand_a
        b[6] = 0x70 | ((rand_a >> 8) as u8 & 0x0f);
        b[7] = (rand_a & 0xff) as u8;
        // variant bits 10 followed by the high 6 bits of rand_b
        b[8] = 0x80 | ((rand_b >> 56) as u8 & 0x3f);
        b[9..16].copy_from_slice(&(rand_b & 0x00ff_ffff_ffff_ffff).to_be_bytes()[1..8]);
        Some(Uuid(b))
    }

    /// The 48-bit `unix_ts_ms` field, or `None` if this UUID does
    /// not carry version 7 (the field layout is version-specific).
    pub fn timestamp_ms(&self) -> Option<u64> {
        if self.version() != Some(7) {
            return None;
        }
        let mut v: u64 = 0;
        for &byte in &self.0[0..6] {
            v = (v << 8) | byte as u64;
        }
        Some(v)
    }

    /// The 12-bit `rand_a` field of a version-7 UUID.
    pub fn rand_a(&self) -> Option<u16> {
        if self.version() != Some(7) {
            return None;
        }
        Some((((self.0[6] & 0x0f) as u16) << 8) | self.0[7] as u16)
    }

    /// The 62-bit `rand_b` field of a version-7 UUID (variant
    /// bits stripped).
    pub fn rand_b(&self) -> Option<u64> {
        if self.version() != Some(7) {
            return None;
        }
        let mut v: u64 = (self.0[8] & 0x3f) as u64;
        for &byte in &self.0[9..16] {
            v = (v << 8) | byte as u64;
        }
        Some(v)
    }

    /// The version nibble (§4.3): the high nibble of octet 6.
    pub fn version(&self) -> Option<u8> {
        let v = self.0[6] >> 4;
        if v == 0 { None } else { Some(v) }
    }

    /// True when the variant bits are the §4.1 `10` pattern.
    pub fn is_rfc_variant(&self) -> bool {
        self.0[8] & 0xc0 == 0x80
    }

    /// True when this UUID is a well-formed UUIDv7: version 7
    /// and the RFC variant.
    pub fn is_v7(&self) -> bool {
        self.version() == Some(7) && self.is_rfc_variant()
    }

    /// Parse the canonical `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`
    /// text form (§4). Hex digits may be upper or lower case;
    /// anything else — wrong length, missing hyphens, non-hex —
    /// is rejected rather than repaired.
    pub fn parse(text: &str) -> Option<Uuid> {
        let bytes = text.as_bytes();
        if bytes.len() != 36 {
            return None;
        }
        let mut out = [0u8; 16];
        let mut nibble = 0usize;
        for (i, &c) in bytes.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return None;
                }
                continue;
            }
            let digit = (c as char).to_digit(16)? as u8;
            if nibble % 2 == 0 {
                out[nibble / 2] = digit << 4;
            } else {
                out[nibble / 2] |= digit;
            }
            nibble += 1;
        }
        if nibble != 32 {
            return None;
        }
        Some(Uuid(out))
    }
}

impl std::fmt::Display for Uuid {
    /// The canonical lowercase text form (§4).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15]
        )
    }
}

/// A monotonic UUIDv7 generator using the §6.2 Method 1
/// (`rand_a` counter) discipline described in the module docs.
#[derive(Clone, Debug, Default)]
pub struct UuidV7Generator {
    last_ts_ms: Option<u64>,
    rand_a_counter: u16,
}

impl UuidV7Generator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Generate the next UUIDv7 for `unix_ts_ms`, drawing the
    /// 62-bit `rand_b` from the caller (a CSPRNG in production;
    /// a fixed value in tests). The returned UUID always
    /// compares strictly greater than every UUID this generator
    /// produced before it, regardless of timestamp regressions.
    ///
    /// Panics only if the 48-bit timestamp space is exhausted
    /// (year 10889), which no caller can reach with a real clock.
    pub fn generate(&mut self, unix_ts_ms: u64, rand_b: u64) -> Uuid {
        let mut ts = match self.last_ts_ms {
            None => unix_ts_ms,
            Some(last) if unix_ts_ms > last => {
                self.rand_a_counter = 0;
                unix_ts_ms
            }
            Some(last) => {
                // Same millisecond, or a clock regression clamped
                // to the last timestamp: advance the counter, and
                // on overflow bump the timestamp instead.
                if self.rand_a_counter == MAX_RAND_A {
                    self.rand_a_counter = 0;
                    last + 1
                } else {
                    self.rand_a_counter += 1;
                    last
                }
            }
        };
        if ts > MAX_TIMESTAMP_MS {
            ts = MAX_TIMESTAMP_MS;
        }
        self.last_ts_ms = Some(ts);
        Uuid::v7_from_parts(ts, self.rand_a_counter, rand_b & MAX_RAND_B)
            .expect("fields are range-checked by construction")
    }

    /// The timestamp the next same-or-earlier-millisecond call
    /// will use (the last emitted timestamp).
    pub fn last_timestamp_ms(&self) -> Option<u64> {
        self.last_ts_ms
    }
}
