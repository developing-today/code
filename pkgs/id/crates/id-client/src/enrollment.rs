//! Slice-2 enrollment spike types (`#7938` child `#15842`).
//!
//! The `#5780` design (§2.1) forbids assuming every Android
//! Keystore/StrongBox combination can generate and use the ID Ed25519
//! identity directly. This module records the spike's storage decision
//! as checkable Rust: which API levels may attempt direct hardware
//! Ed25519, what the encrypted-key-envelope fallback looks like, which
//! paths must stay out of Android backup, and how secret bytes are
//! lifetime-bounded. It performs no Android API calls and handles no
//! real user keys — all secret material here is test-only.
//!
//! Provenance rule for this file: every API-level claim is
//! **doc-derived** (AOSP Keystore documentation and contemporaneous
//! reports place Keystore Ed25519 generation at API 33 / Android 13)
//! until a real-device or emulator run confirms it. Nothing here is
//! labelled emulator-proven or device-proven; see
//! `pkgs/id/android/SPIKE-02-identity-enrollment.md` for the matrix and
//! the outstanding on-device confirmation.

/// First API level where doc sources report direct Ed25519 generation
/// in Android Keystore (Android 13). Doc-derived, not device-proven:
/// the on-device confirmation is still owed (see the spike record).
pub const DOC_DERIVED_DIRECT_ED25519_API: u32 = 33;

/// Whether doc sources report direct Keystore Ed25519 generation at
/// `api_level`. This is the spike's support verdict in executable form;
/// on-device confirmation may narrow it (e.g. StrongBox absence on
/// specific devices) but must never widen it silently.
#[must_use]
pub const fn direct_keystore_ed25519_supported(api_level: u32) -> bool {
    api_level >= DOC_DERIVED_DIRECT_ED25519_API
}

/// Hardware level of the Keystore wrapping key used by the envelope
/// fallback. The level is always reported honestly: software backing
/// is never labelled StrongBox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrappingKeyLevel {
    /// StrongBox (dedicated secure element) generated the AES wrap key.
    StrongBox,
    /// Platform Keystore (TEE) generated the AES wrap key.
    Tee,
    /// No hardware backing was available; the wrap key is
    /// software-backed. An explicit setup choice, never a silent
    /// downgrade.
    Software,
}

impl WrappingKeyLevel {
    /// True when the wrapping key is backed by hardware (StrongBox or TEE).
    #[must_use]
    pub const fn is_hardware_backed(&self) -> bool {
        matches!(self, Self::StrongBox | Self::Tee)
    }

    /// Stable lowercase identifier for diagnostics and telemetry.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::StrongBox => "strongbox",
            Self::Tee => "tee",
            Self::Software => "software",
        }
    }
}

/// Where the ID identity key lives on this device, per the §2.1
/// decision ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoragePosture {
    /// Direct hardware-backed non-exportable Ed25519 signing key —
    /// only where a real-device spike has verified algorithm + API
    /// level. Not selectable on doc evidence alone.
    DirectHardwareEd25519,
    /// Encrypted key envelope in app-private storage, AES wrap key
    /// from hardware (StrongBox preferred, TEE otherwise).
    EnvelopedHardwareWrap(WrappingKeyLevel),
    /// Envelope fallback with a software-backed wrap key, chosen
    /// explicitly at setup with the posture disclosed.
    EnvelopedSoftwareWrap,
}

impl StoragePosture {
    /// True when this storage posture relies on hardware-backed key material.
    #[must_use]
    pub const fn is_hardware_backed(&self) -> bool {
        match self {
            Self::DirectHardwareEd25519 => true,
            Self::EnvelopedHardwareWrap(level) => level.is_hardware_backed(),
            Self::EnvelopedSoftwareWrap => false,
        }
    }

    /// True when the Ed25519 key is stored inside an encrypted key envelope.
    #[must_use]
    pub const fn is_enveloped(&self) -> bool {
        matches!(
            self,
            Self::EnvelopedHardwareWrap(_) | Self::EnvelopedSoftwareWrap
        )
    }

    /// Wrapping key hardware level for enveloped postures, or `None` for
    /// direct hardware Ed25519 signing keys.
    #[must_use]
    pub const fn wrapping_level(&self) -> Option<WrappingKeyLevel> {
        match self {
            Self::DirectHardwareEd25519 => None,
            Self::EnvelopedHardwareWrap(level) => Some(*level),
            Self::EnvelopedSoftwareWrap => Some(WrappingKeyLevel::Software),
        }
    }
}

/// Spike decision ladder (§2.1, rules 1–3) in executable form.
///
/// `strongbox_present` reports whether this device exposes StrongBox.
/// Levels below [`DOC_DERIVED_DIRECT_ED25519_API`] always take the
/// envelope fallback; levels at or above it take the envelope fallback
/// too until a real-device run promotes them to
/// [`StoragePosture::DirectHardwareEd25519`].
#[must_use]
pub const fn recommended_posture(api_level: u32, strongbox_present: bool) -> StoragePosture {
    let _ = api_level;
    if strongbox_present {
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
    } else {
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
    }
}

/// File-name suffixes that must be excluded from Android cloud,
/// device-to-device, and auto backup. Key envelopes, recovery
/// secrets, and delegation signing material are never backed up;
/// the local journal's backup/export choice is separate and never
/// implies key recovery.
pub const BACKUP_EXCLUDED_SUFFIXES: &[&str] =
    &[".keyenvelope", ".idkey", ".recoverycodes", ".delegation"];

/// True when `path` names backup-excluded key material.
#[must_use]
pub fn is_backup_excluded(path: &str) -> bool {
    BACKUP_EXCLUDED_SUFFIXES
        .iter()
        .any(|suffix| path.ends_with(suffix))
}

/// A short-lived plaintext secret buffer: zeroized on drop and on
/// explicit [`SecretBuffer::zeroize`].
///
/// Spike prototype for the §2.1 rule "decrypt only for signing, keep
/// plaintext lifetime short, and zeroize Rust-side secret buffers
/// where possible". The platform boundary exposes sign operations or
/// a short-lived handle to Rust — never a long-lived plaintext seed.
#[derive(Debug)]
pub struct SecretBuffer {
    bytes: Vec<u8>,
}

impl SecretBuffer {
    /// Copy `secret` into a lifetime-bounded buffer.
    #[must_use]
    pub fn new(secret: &[u8]) -> Self {
        Self {
            bytes: secret.to_vec(),
        }
    }

    /// Borrow the plaintext for one signing operation.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.bytes
    }

    /// Number of secret bytes held in this buffer.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// True when this buffer holds zero bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Zeroize in place; the buffer stays usable afterwards.
    pub fn zeroize(&mut self) {
        for byte in self.bytes.iter_mut() {
            *byte = 0;
        }
    }

    /// True when every byte is zero (test hook for the zeroization
    /// guarantee; not a security proof against compiler retention).
    #[must_use]
    pub fn is_zeroed(&self) -> bool {
        self.bytes.iter().all(|byte| *byte == 0)
    }
}

impl Drop for SecretBuffer {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_key_level_hardware_backing_and_labels() {
        assert!(WrappingKeyLevel::StrongBox.is_hardware_backed());
        assert!(WrappingKeyLevel::Tee.is_hardware_backed());
        assert!(!WrappingKeyLevel::Software.is_hardware_backed());

        assert_eq!(WrappingKeyLevel::StrongBox.label(), "strongbox");
        assert_eq!(WrappingKeyLevel::Tee.label(), "tee");
        assert_eq!(WrappingKeyLevel::Software.label(), "software");
    }

    #[test]
    fn storage_posture_predicates_and_wrapping_levels() {
        let direct = StoragePosture::DirectHardwareEd25519;
        assert!(direct.is_hardware_backed());
        assert!(!direct.is_enveloped());
        assert_eq!(direct.wrapping_level(), None);

        let strongbox = StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox);
        assert!(strongbox.is_hardware_backed());
        assert!(strongbox.is_enveloped());
        assert_eq!(
            strongbox.wrapping_level(),
            Some(WrappingKeyLevel::StrongBox)
        );

        let tee = StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee);
        assert!(tee.is_hardware_backed());
        assert!(tee.is_enveloped());
        assert_eq!(tee.wrapping_level(), Some(WrappingKeyLevel::Tee));

        let software = StoragePosture::EnvelopedSoftwareWrap;
        assert!(!software.is_hardware_backed());
        assert!(software.is_enveloped());
        assert_eq!(software.wrapping_level(), Some(WrappingKeyLevel::Software));
    }

    #[test]
    fn recommended_posture_and_backup_exclusion() {
        assert!(!direct_keystore_ed25519_supported(32));
        assert!(direct_keystore_ed25519_supported(33));

        assert_eq!(
            recommended_posture(34, true),
            StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
        );
        assert_eq!(
            recommended_posture(34, false),
            StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
        );

        assert!(is_backup_excluded("identity.keyenvelope"));
        assert!(is_backup_excluded("device.idkey"));
        assert!(!is_backup_excluded("journal.sqlite"));
    }

    #[test]
    fn secret_buffer_len_empty_and_zeroize() {
        let empty = SecretBuffer::new(&[]);
        assert_eq!(empty.len(), 0);
        assert!(empty.is_empty());
        assert!(empty.is_zeroed());

        let mut buf = SecretBuffer::new(b"test-seed");
        assert_eq!(buf.len(), 9);
        assert!(!buf.is_empty());
        assert!(!buf.is_zeroed());
        assert_eq!(buf.expose(), b"test-seed");

        buf.zeroize();
        assert_eq!(buf.len(), 9);
        assert!(buf.is_zeroed());
    }
}
