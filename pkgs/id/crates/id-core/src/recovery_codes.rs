//! Recovery codes and their slot commitments (#5888 §3, #20411).
//!
//! The code model of the #5888 decision record
//! (`doc/2026-11-08T10-03-00Z_design_id_recovery_codes`), as the shared,
//! host-testable API that native setup (#5884) and the firmware setup
//! slice (#5783) build on.
//!
//! This module covers §3.1 (format and input normalisation), §3.2
//! (entropy and key derivation) and the per-slot commitment of §3.3. It
//! does not build, sign or publish the `RecoverySet` object, and it does
//! not redeem codes (§5); those are later slices of #20411.
//!
//! The derivation, exactly as §3.2 records it:
//!
//! ```text
//! seed_bytes       = CSPRNG(13 bytes); seed_bytes[0] &= 0x0f   (100 bits)
//! code             = Crockford base32 of the 100-bit big-endian integer
//! info             = "id-recovery-key-v1" || uint8(slot)
//! recovery_sk_seed = HKDF-SHA256(IKM = seed_bytes,
//!                                salt = identity_id_raw, info, L = 32)
//! recovery_pk      = Ed25519 public key of that RFC 8032 private seed
//! commitment       = SHA-256(the 32 raw bytes of recovery_pk)
//! ```
//!
//! Everything a code derives comes from the 100 bits it prints, so the
//! seed that reaches HKDF at redemption is the one that reached it at
//! setup. HKDF, SHA-256 and Ed25519 come from the `hkdf`, `sha2` and
//! `ed25519-dalek` crates; nothing here is a handwritten primitive.
//!
//! Secret handling: codes and seeds live in `Zeroizing` buffers and their
//! `Debug` output is redacted. Normalisation errors name a character by
//! its position only, never the character, so a mistyped code is not
//! echoed into a log. No claim is made that every copy a caller makes
//! is erased.

use ed25519_dalek::{SigningKey, VerifyingKey};
use hkdf::Hkdf;
use rand::RngExt as _;
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// Exactly ten slots per recovery set (#5888 §12 invariant 3).
pub const RECOVERY_SLOT_COUNT: usize = 10;

/// Canonical code length: 20 Crockford base32 symbols (#5888 §3.1).
pub const RECOVERY_CODE_LEN: usize = 20;

/// Seed length in bytes: 13 bytes whose top four bits are zero, so
/// exactly the 100 bits a code carries (#5888 §3.2).
pub const RECOVERY_SEED_LEN: usize = 13;

/// HKDF `info` prefix; the slot index byte follows it (#5888 §3.2).
pub const RECOVERY_KEY_INFO: &[u8] = b"id-recovery-key-v1";

/// The Crockford base32 alphabet (no `I`, `L`, `O`, `U`).
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Bits a code carries.
const CODE_BITS: u32 = 100;

/// Why a typed code was refused. Never carries the code's text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecoveryCodeError {
    /// A character outside the alphabet and the folds of §3.1. The
    /// position counts characters of the input as typed, from 1.
    #[error("recovery code character {position} is not allowed")]
    InvalidCharacter {
        /// 1-based position in the input as typed.
        position: usize,
    },
    /// After separators are removed the code is not 20 symbols long.
    #[error("a recovery code has {expected} characters, not {found}")]
    WrongLength {
        /// Always [`RECOVERY_CODE_LEN`].
        expected: usize,
        /// Symbols left after removing spaces and dashes.
        found: usize,
    },
    /// A slot index outside `0..10`.
    #[error("recovery slot {0} is out of range (0 to 9)")]
    SlotOutOfRange(u8),
}

/// A slot index, `0..=9`. Not secret: it says which commitment a code
/// is checked against, and it is printed beside the code ("Code 3 of
/// 10") (#5888 §3.1, §13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecoverySlot(u8);

impl RecoverySlot {
    /// A slot index, refused outside `0..10`.
    pub fn new(index: u8) -> Result<Self, RecoveryCodeError> {
        if usize::from(index) < RECOVERY_SLOT_COUNT {
            Ok(Self(index))
        } else {
            Err(RecoveryCodeError::SlotOutOfRange(index))
        }
    }

    /// The index as stored and hashed (`uint8(slot_i)`).
    pub const fn index(self) -> u8 {
        self.0
    }

    /// The ten slots, in order.
    pub fn all() -> impl Iterator<Item = Self> {
        (0u8..).take(RECOVERY_SLOT_COUNT).map(Self)
    }

    /// The human label, counted from 1: "Code 3 of 10" for index 2.
    pub fn label(self) -> String {
        format!("Code {} of {}", self.0 + 1, RECOVERY_SLOT_COUNT)
    }
}

/// Versioned HKDF domain and recovery slot, encoded as the §3.2 tuple
/// `("id-recovery-key-v1", uint8(slot))`.
#[derive(Debug, Clone, Copy)]
struct RecoveryKeyInfo(RecoverySlot);

impl RecoveryKeyInfo {
    const fn for_slot(slot: RecoverySlot) -> Self {
        Self(slot)
    }

    fn encode(self) -> [u8; RECOVERY_KEY_INFO.len() + 1] {
        let mut info = [0; RECOVERY_KEY_INFO.len() + 1];
        info[..RECOVERY_KEY_INFO.len()].copy_from_slice(RECOVERY_KEY_INFO);
        info[RECOVERY_KEY_INFO.len()] = self.0.index();
        info
    }
}

/// The 100 random bits behind one code, as the 13 big-endian bytes HKDF
/// consumes; the top four bits are always zero.
pub struct RecoverySeed(Zeroizing<[u8; RECOVERY_SEED_LEN]>);

impl RecoverySeed {
    /// A seed from 13 bytes of caller-supplied entropy. The top four bits
    /// are cleared, as §3.2 requires, so any 13 random bytes give exactly
    /// 100 random bits. The caller's array is wiped.
    pub fn from_entropy(mut entropy: [u8; RECOVERY_SEED_LEN]) -> Self {
        let mut bytes = Zeroizing::new(entropy);
        entropy.zeroize();
        bytes[0] &= 0x0f;
        Self(bytes)
    }

    /// A fresh seed from the thread-local CSPRNG.
    pub fn generate() -> Self {
        let mut entropy = [0u8; RECOVERY_SEED_LEN];
        rand::rng().fill(&mut entropy);
        Self::from_entropy(entropy)
    }

    /// The seed a code carries: the same 13 bytes the code was made from.
    pub fn from_code(code: &RecoveryCode) -> Self {
        let mut value = Zeroizing::new(0u128);
        for &symbol in code.0.as_bytes() {
            // A RecoveryCode holds only alphabet symbols.
            let digit = ALPHABET
                .iter()
                .position(|&a| a == symbol)
                .map_or(0, |d| d as u128);
            *value = (*value << 5) | digit;
        }
        let wide = Zeroizing::new(value.to_be_bytes());
        let mut bytes = Zeroizing::new([0u8; RECOVERY_SEED_LEN]);
        bytes.copy_from_slice(&wide[16 - RECOVERY_SEED_LEN..]);
        Self(bytes)
    }

    /// The code that carries this seed.
    pub fn to_code(&self) -> RecoveryCode {
        let mut wide = Zeroizing::new([0u8; 16]);
        wide[16 - RECOVERY_SEED_LEN..].copy_from_slice(&self.0[..]);
        let value = Zeroizing::new(u128::from_be_bytes(*wide));
        let mut text = Zeroizing::new(String::with_capacity(RECOVERY_CODE_LEN));
        for i in (0..RECOVERY_CODE_LEN).rev() {
            let digit = ((*value >> (5 * i)) & 0x1f) as usize;
            text.push(char::from(ALPHABET[digit]));
        }
        debug_assert_eq!(*value >> CODE_BITS, 0);
        RecoveryCode(text)
    }

    /// The 13 bytes HKDF takes as its input keying material.
    pub fn as_bytes(&self) -> &[u8; RECOVERY_SEED_LEN] {
        &self.0
    }

    /// The Ed25519 signing key for `slot` of the identity whose stable
    /// 32-byte identifier is `identity_id_raw` (#5888 §3.2). The 32-byte
    /// HKDF output is the RFC 8032 private seed, passed unchanged.
    pub fn signing_key(&self, identity_id_raw: &[u8; 32], slot: RecoverySlot) -> SigningKey {
        // hkdf-audit: info=versioned recovery-key domain plus the slot index, expanded below
        let hkdf = Hkdf::<Sha256>::new(Some(&identity_id_raw[..]), &self.0[..]);
        let info = RecoveryKeyInfo::for_slot(slot).encode();
        let mut sk_seed = Zeroizing::new([0u8; 32]);
        // 32 bytes is one SHA-256 block; HKDF refuses only above 255 blocks.
        // hkdf-audit: info=RECOVERY_KEY_INFO plus the recovery slot index
        if hkdf.expand(&info, &mut sk_seed[..]).is_err() {
            unreachable!("HKDF-SHA256 always expands to 32 bytes");
        }
        SigningKey::from_bytes(&sk_seed)
    }

    /// The public key for `slot`, the one whose hash is committed.
    pub fn public_key(&self, identity_id_raw: &[u8; 32], slot: RecoverySlot) -> VerifyingKey {
        self.signing_key(identity_id_raw, slot).verifying_key()
    }

    /// The slot commitment for this seed (#5888 §3.2, §3.3).
    pub fn commitment(&self, identity_id_raw: &[u8; 32], slot: RecoverySlot) -> RecoveryCommitment {
        RecoveryCommitment::of_public_key(&self.public_key(identity_id_raw, slot))
    }
}

impl std::fmt::Debug for RecoverySeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoverySeed(<redacted>)")
    }
}

/// A recovery code in canonical form: 20 uppercase Crockford base32
/// symbols, no separators (#5888 §3.1).
pub struct RecoveryCode(Zeroizing<String>);

impl RecoveryCode {
    /// Normalise a typed code (#5888 §3.1, §12 invariant 12): fold case,
    /// strip ASCII spaces and `-`, fold `I`/`L` to `1` and `O` to `0`,
    /// and refuse every other character rather than guess.
    pub fn parse(input: &str) -> Result<Self, RecoveryCodeError> {
        let mut text = Zeroizing::new(String::with_capacity(RECOVERY_CODE_LEN));
        for (index, ch) in input.chars().enumerate() {
            if ch == ' ' || ch == '-' {
                continue;
            }
            let folded = match ch.to_ascii_uppercase() {
                'I' | 'L' => '1',
                'O' => '0',
                c if c.is_ascii() && ALPHABET.contains(&(c as u8)) => c,
                _ => {
                    return Err(RecoveryCodeError::InvalidCharacter {
                        position: index + 1,
                    });
                }
            };
            text.push(folded);
        }
        if text.len() != RECOVERY_CODE_LEN {
            return Err(RecoveryCodeError::WrongLength {
                expected: RECOVERY_CODE_LEN,
                found: text.len(),
            });
        }
        Ok(Self(text))
    }

    /// The canonical 20-symbol form.
    pub fn canonical(&self) -> &str {
        &self.0
    }

    /// The printed form: five groups of four, `XXXX-XXXX-XXXX-XXXX-XXXX`.
    pub fn printed(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(RECOVERY_CODE_LEN + 4));
        for (i, ch) in self.0.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                out.push('-');
            }
            out.push(ch);
        }
        out
    }

    /// The seed this code carries.
    pub fn seed(&self) -> RecoverySeed {
        RecoverySeed::from_code(self)
    }

    /// Whether this code, for `slot` of this identity, opens `commitment`.
    /// A code from another slot or another identity never does (#5888
    /// §12 invariant 4).
    pub fn matches(
        &self,
        identity_id_raw: &[u8; 32],
        slot: RecoverySlot,
        commitment: &RecoveryCommitment,
    ) -> bool {
        self.seed().commitment(identity_id_raw, slot) == *commitment
    }
}

impl std::fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryCode(<redacted>)")
    }
}

impl PartialEq for RecoveryCode {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes() == other.0.as_bytes()
    }
}

impl Eq for RecoveryCode {}

/// `SHA-256(recovery_pk)`, the only per-slot material that is ever
/// stored, synced or served (#5888 §3.3, §12 invariant 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecoveryCommitment(pub [u8; 32]);

impl RecoveryCommitment {
    /// The commitment to a recovery public key: SHA-256 of its 32 raw bytes.
    pub fn of_public_key(public_key: &VerifyingKey) -> Self {
        Self(Sha256::digest(public_key.as_bytes()).into())
    }
}

/// One setup's ten codes and their commitments. The codes are for the
/// user to save and are dropped (and wiped) with this value; only
/// [`GeneratedRecoveryCodes::commitments`] may be kept.
pub struct GeneratedRecoveryCodes {
    codes: Vec<RecoveryCode>,
    commitments: [RecoveryCommitment; RECOVERY_SLOT_COUNT],
}

impl GeneratedRecoveryCodes {
    /// Ten fresh codes for the identity, from the thread-local CSPRNG.
    pub fn generate(identity_id_raw: &[u8; 32]) -> Self {
        Self::from_entropy(identity_id_raw, |_| {
            let mut entropy = [0u8; RECOVERY_SEED_LEN];
            rand::rng().fill(&mut entropy);
            entropy
        })
    }

    /// Ten codes from injected entropy, one call per slot in order. For
    /// deterministic host fixtures and for targets with their own RNG.
    pub fn from_entropy(
        identity_id_raw: &[u8; 32],
        mut entropy: impl FnMut(RecoverySlot) -> [u8; RECOVERY_SEED_LEN],
    ) -> Self {
        let mut codes = Vec::with_capacity(RECOVERY_SLOT_COUNT);
        let mut commitments = [RecoveryCommitment([0u8; 32]); RECOVERY_SLOT_COUNT];
        for slot in RecoverySlot::all() {
            let seed = RecoverySeed::from_entropy(entropy(slot));
            commitments[usize::from(slot.index())] = seed.commitment(identity_id_raw, slot);
            codes.push(seed.to_code());
        }
        Self { codes, commitments }
    }

    /// The code for `slot`, to show or print once.
    pub fn code(&self, slot: RecoverySlot) -> &RecoveryCode {
        &self.codes[usize::from(slot.index())]
    }

    /// The ten slot commitments, in slot order: the public half.
    pub const fn commitments(&self) -> &[RecoveryCommitment; RECOVERY_SLOT_COUNT] {
        &self.commitments
    }
}

impl std::fmt::Debug for GeneratedRecoveryCodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedRecoveryCodes")
            .field("codes", &"<redacted>")
            .field("commitments", &self.commitments)
            .finish()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn hex(bytes: &[u8]) -> String {
        crate::hex::hex_encode(bytes)
    }

    /// The §3.2 interoperability vector's identity and seed.
    fn vector_identity() -> [u8; 32] {
        std::array::from_fn(|i| u8::try_from(i).unwrap())
    }

    fn vector_seed() -> RecoverySeed {
        RecoverySeed::from_entropy(std::array::from_fn(|i| u8::try_from(i).unwrap()))
    }

    proptest! {
        /// Oracle: #5888 §3.2 encodes the versioned domain followed by uint8(slot).
        #[test]
        fn recovery_key_info_encodes_domain_and_slot(index in 0u8..u8::try_from(RECOVERY_SLOT_COUNT).unwrap()) {
            let slot = RecoverySlot::new(index).unwrap();
            let info = RecoveryKeyInfo::for_slot(slot).encode();

            prop_assert_eq!(&info[..RECOVERY_KEY_INFO.len()], RECOVERY_KEY_INFO);
            prop_assert_eq!(info[RECOVERY_KEY_INFO.len()], index);
        }
    }

    #[test]
    fn recovery_key_info_is_unique_for_each_slot() {
        let info: std::collections::HashSet<_> = RecoverySlot::all()
            .map(|slot| RecoveryKeyInfo::for_slot(slot).encode())
            .collect();

        assert_eq!(info.len(), RECOVERY_SLOT_COUNT);
    }

    /// Oracle: #5888 §3.2's published vector, every row.
    #[test]
    fn the_published_5888_vector_derives_exactly() {
        let identity = vector_identity();
        let seed = vector_seed();
        let slot = RecoverySlot::new(0).unwrap();

        assert_eq!(
            seed.to_code().printed().as_str(),
            "0082-0C20-A1G7-104G-M2RC"
        );

        // hkdf-audit: legacy=RFC 5869 extract-only test oracle pins salt and IKM ordering
        let (prk, _) = Hkdf::<Sha256>::extract(Some(&identity[..]), &seed.as_bytes()[..]);
        assert_eq!(
            hex(prk.as_slice()),
            "79a16fb829d0002342d172baa194f1da47f39ab13c6ae8b5f1d3161cec835765"
        );
        assert_eq!(
            hex(&seed.signing_key(&identity, slot).to_bytes()),
            "ff8bb0c3394081cb029d87da441dd3f444ea6e508e6d6c8d1d175a11e210f99a"
        );
        assert_eq!(
            hex(seed.public_key(&identity, slot).as_bytes()),
            "bf84a3db9047871d529efc602dfef543cf0a620fd3bc0fe944f5fe447b2f513f"
        );
        assert_eq!(
            hex(&seed.commitment(&identity, slot).0),
            "1177777cf67e33ed69e0746c5569f0a8638d3e4ac661bffc225889c7f8407163"
        );
    }

    /// Oracle: #5888 §3.2 — redemption decodes the printed code back to
    /// the same 13 bytes, so the typed vector code opens its commitment.
    #[test]
    fn the_typed_vector_code_opens_its_published_commitment() {
        let identity = vector_identity();
        let slot = RecoverySlot::new(0).unwrap();
        let typed = RecoveryCode::parse("0082-0c20-a1g7-104g-m2rc").unwrap();
        assert_eq!(typed.seed().as_bytes(), vector_seed().as_bytes());
        let published = RecoveryCommitment(std::array::from_fn(|i| {
            u8::from_str_radix(
                &"1177777cf67e33ed69e0746c5569f0a8638d3e4ac661bffc225889c7f8407163"
                    [2 * i..2 * i + 2],
                16,
            )
            .unwrap()
        }));
        assert!(typed.matches(&identity, slot, &published));
    }

    /// Oracle: #5888 §3.2 — the four high bits are cleared, so only the
    /// 100 printed bits reach HKDF.
    #[test]
    fn entropy_high_bits_never_reach_the_seed() {
        let a = RecoverySeed::from_entropy([0xff; RECOVERY_SEED_LEN]);
        let b = RecoverySeed::from_entropy({
            let mut e = [0xff; RECOVERY_SEED_LEN];
            e[0] = 0x0f;
            e
        });
        assert_eq!(a.as_bytes()[0], 0x0f);
        assert_eq!(a.as_bytes(), b.as_bytes());
        assert_eq!(a.to_code().canonical(), "ZZZZZZZZZZZZZZZZZZZZ");
    }

    /// Oracle: #5888 §3.1 — case, spaces, dashes and the I/L/O folds are
    /// accepted; the canonical form is uppercase with no separators.
    #[test]
    fn normalisation_folds_case_separators_and_lookalikes() {
        let canonical = RecoveryCode::parse("0082-0C20-A1G7-104G-M2RC").unwrap();
        for typed in [
            "00820C20A1G7104GM2RC",
            "0082 0c20 a1g7 104g m2rc",
            "oo82-oC2o-AiG7-lO4G-M2RC",
            "OO82-OC2O-AIG7-LO4G-M2RC",
            "  0082--0C20-A1G7-104G-M2RC ",
        ] {
            assert_eq!(RecoveryCode::parse(typed).unwrap(), canonical, "{typed}");
        }
        assert_eq!(canonical.canonical(), "00820C20A1G7104GM2RC");
    }

    /// Oracle: #5888 §3.1 / §12 invariant 12 — anything outside the
    /// alphabet and its folds is refused, by position, without echoing it.
    #[test]
    fn normalisation_refuses_everything_else() {
        for (typed, position) in [
            ("U082-0C20-A1G7-104G-M2RC", 1),
            ("0082_0C20-A1G7-104G-M2RC", 5),
            ("0082\t0C20A1G7104GM2RC", 5),
            ("0082-0C20-A1G7-104G-M2R\u{0421}", 24),
            ("0082-0C20-A1G7-104G-M2R\u{200b}C", 24),
            ("0082-0C20-A1G7-104G-M2R\u{1b}C", 24),
        ] {
            let err = RecoveryCode::parse(typed).unwrap_err();
            assert_eq!(
                err,
                RecoveryCodeError::InvalidCharacter { position },
                "{typed:?}"
            );
            assert!(!err.to_string().contains("0082"));
        }
        assert_eq!(
            RecoveryCode::parse("0082-0C20-A1G7-104G-M2R").unwrap_err(),
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 19
            }
        );
        assert_eq!(
            RecoveryCode::parse("0082-0C20-A1G7-104G-M2RCX").unwrap_err(),
            RecoveryCodeError::WrongLength {
                expected: 20,
                found: 21
            }
        );
        assert!(RecoveryCode::parse("").is_err());
    }

    /// Oracle: #5888 §12 invariant 4 — derivation is domain-separated by
    /// slot and bound to the identity, so a code opens only its own slot.
    #[test]
    fn a_code_opens_only_its_own_slot_and_identity() {
        let identity = vector_identity();
        let other_identity = [0xa5u8; 32];
        let code = vector_seed().to_code();
        let slot3 = RecoverySlot::new(3).unwrap();
        let slot7 = RecoverySlot::new(7).unwrap();
        let c3 = code.seed().commitment(&identity, slot3);
        assert!(code.matches(&identity, slot3, &c3));
        assert!(!code.matches(&identity, slot7, &c3));
        assert!(!code.matches(&other_identity, slot3, &c3));
        assert_ne!(c3, code.seed().commitment(&identity, slot7));
    }

    /// Oracle: #5888 §3.1 / §13 — slots are 0 to 9, labelled from 1.
    #[test]
    fn slots_are_zero_to_nine() {
        assert_eq!(RecoverySlot::all().count(), RECOVERY_SLOT_COUNT);
        assert_eq!(RecoverySlot::new(9).unwrap().label(), "Code 10 of 10");
        assert_eq!(RecoverySlot::new(2).unwrap().label(), "Code 3 of 10");
        assert_eq!(
            RecoverySlot::new(10).unwrap_err(),
            RecoveryCodeError::SlotOutOfRange(10)
        );
    }

    /// Oracle: #5888 §3.3 / §12 invariants 1 and 3 — ten codes, each
    /// opening its own commitment and no other; the debug form of the
    /// set and of each code never shows a code.
    #[test]
    fn a_generated_set_has_ten_codes_that_open_their_own_commitments() {
        let identity = [7u8; 32];
        let set = GeneratedRecoveryCodes::generate(&identity);
        let mut seen = std::collections::HashSet::new();
        for slot in RecoverySlot::all() {
            let code = set.code(slot);
            assert!(seen.insert(code.canonical().to_owned()), "duplicate code");
            for other in RecoverySlot::all() {
                assert_eq!(
                    code.matches(
                        &identity,
                        other,
                        &set.commitments()[usize::from(other.index())]
                    ),
                    other == slot
                );
            }
            assert!(!format!("{code:?}").contains(code.canonical()));
            assert!(!format!("{set:?}").contains(code.canonical()));
        }
    }

    /// Injected entropy gives a deterministic set, slot by slot.
    #[test]
    fn injected_entropy_is_deterministic_per_slot() {
        let identity = vector_identity();
        let a = GeneratedRecoveryCodes::from_entropy(&identity, |s| [s.index(); 13]);
        let b = GeneratedRecoveryCodes::from_entropy(&identity, |s| [s.index(); 13]);
        assert_eq!(a.commitments(), b.commitments());
        let first = RecoverySlot::new(0).unwrap();
        assert_eq!(a.code(first).canonical(), "00000000000000000000");
    }

    proptest! {
        /// Oracle: #5888 §3.2 — seed → code → seed is the identity on
        /// the 100 bits, and the printed form parses back.
        #[test]
        fn seed_code_round_trip(entropy in proptest::array::uniform13(any::<u8>())) {
            let seed = RecoverySeed::from_entropy(entropy);
            let code = seed.to_code();
            prop_assert_eq!(code.canonical().len(), RECOVERY_CODE_LEN);
            prop_assert!(code.canonical().bytes().all(|b| ALPHABET.contains(&b)));
            let decoded = code.seed();
            prop_assert_eq!(decoded.as_bytes(), seed.as_bytes());
            let reparsed = RecoveryCode::parse(&code.printed()).unwrap();
            let reparsed_seed = reparsed.seed();
            prop_assert_eq!(reparsed_seed.as_bytes(), seed.as_bytes());
        }

        /// Any parse that succeeds yields a canonical code that parses to
        /// itself.
        #[test]
        fn parse_is_idempotent(input in "[0-9A-Za-z \\-]{0,30}") {
            if let Ok(code) = RecoveryCode::parse(&input) {
                let again = RecoveryCode::parse(code.canonical()).unwrap();
                prop_assert_eq!(again.canonical(), code.canonical());
            }
        }
    }
}
