//! Strict DER (ITU-T X.690) parsing lint (#25593).
//!
//! Oracle: the issue's acceptance criteria — X.509 / CRL /
//! OCSP / ECDSA verification boundaries must not accept
//! permissive BER decoding of raw received bytes. DER is
//! the canonical subset of BER: lengths are minimal and
//! definite, INTEGERs are minimally encoded, BOOLEAN is
//! exactly 0x00 or 0xFF, BIT STRING padding bits are zero,
//! and no trailing bytes follow the top-level value. A
//! decoder that falls back to BER at a verification
//! boundary accepts encodings the signer never produced
//! and re-opens parser-differential attacks.
//!
//! The lint is pure: it consumes snapshots of decoder
//! configurations and emits findings. It performs no I/O.

/// The strict-DER checks a boundary decoder must enforce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DerChecks {
    /// Lengths are definite and minimally encoded.
    pub minimal_definite_length: bool,
    /// INTEGERs use the minimal two's-complement form.
    pub minimal_integer: bool,
    /// BOOLEAN true is exactly 0xFF.
    pub boolean_ff_only: bool,
    /// Unused bits in the final BIT STRING octet are zero.
    pub bitstring_padding_zeroed: bool,
    /// Bytes after the top-level value are rejected.
    pub reject_trailing_bytes: bool,
}

impl DerChecks {
    /// All five strict-DER checks enabled.
    pub fn strict() -> Self {
        DerChecks {
            minimal_definite_length: true,
            minimal_integer: true,
            boolean_ff_only: true,
            bitstring_padding_zeroed: true,
            reject_trailing_bytes: true,
        }
    }

    /// Names of the checks that are not enabled, in a
    /// stable order for scheduled diffs.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.minimal_definite_length {
            out.push("minimal_definite_length");
        }
        if !self.minimal_integer {
            out.push("minimal_integer");
        }
        if !self.boolean_ff_only {
            out.push("boolean_ff_only");
        }
        if !self.bitstring_padding_zeroed {
            out.push("bitstring_padding_zeroed");
        }
        if !self.reject_trailing_bytes {
            out.push("reject_trailing_bytes");
        }
        out
    }

    /// Whether every strict-DER check is enabled.
    pub fn complete(&self) -> bool {
        self.missing().is_empty()
    }
}

/// One decoder-use snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoderSnapshot {
    pub path: String,
    /// True at an X.509 / CRL / OCSP / ECDSA verification
    /// boundary.
    pub verification_boundary: bool,
    /// True when the decoder accepts permissive BER
    /// (indefinite lengths, non-minimal forms) instead of
    /// strict DER only.
    pub permissive_ber: bool,
    /// The strict-DER checks the decoder enforces.
    pub checks: DerChecks,
    /// True when the decoded bytes arrive from the network
    /// or another untrusted source.
    pub raw_received_bytes: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DerRule {
    /// A permissive BER decoder at a verification
    /// boundary over raw received bytes.
    PermissiveBerAtBoundary,
    /// A verification-boundary decoder missing one or
    /// more strict-DER checks.
    MissingStrictDerCheck,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerFinding {
    pub rule: DerRule,
    pub subject: String,
    pub detail: String,
}

/// Run the lint over decoder snapshots. Findings follow
/// input order, so output is stable for scheduled diffs.
pub fn lint(decoders: &[DecoderSnapshot]) -> Vec<DerFinding> {
    let mut findings = Vec::new();
    for d in decoders {
        if !d.verification_boundary {
            continue;
        }
        if d.permissive_ber && d.raw_received_bytes {
            findings.push(DerFinding {
                rule: DerRule::PermissiveBerAtBoundary,
                subject: d.path.clone(),
                detail: format!(
                    "{} decodes raw received bytes at a verification boundary \
                     with a permissive BER decoder: BER fallback accepts \
                     non-canonical encodings (indefinite/non-minimal lengths, \
                     non-minimal INTEGERs) that strict DER (X.690) rejects",
                    d.path
                ),
            });
        }
        let missing = d.checks.missing();
        if !missing.is_empty() {
            findings.push(DerFinding {
                rule: DerRule::MissingStrictDerCheck,
                subject: d.path.clone(),
                detail: format!(
                    "{} is missing strict DER check(s) at a verification \
                     boundary: {}",
                    d.path,
                    missing.join(", ")
                ),
            });
        }
    }
    findings
}
