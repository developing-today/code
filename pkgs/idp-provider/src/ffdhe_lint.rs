//! TLS FFDHE safe-prime policy audit (issue #25431).
//!
//! Oracles: RFC 7919 defines the negotiated FFDHE groups
//! ffdhe2048, ffdhe3072, ffdhe4096, ffdhe6144 and ffdhe8192 — the
//! only finite-field groups a listener may offer. Custom DH
//! parameters (a locally generated `dhparam` file) are outside
//! that registry and, below 2048 bits, below the safe-prime floor
//! entirely. ECDHE groups (x25519, secp256r1) must be preferred:
//! any FFDHE group listed ahead of every ECDHE group defeats the
//! preference wherever server order is honoured.

/// One TLS listener's group configuration, reduced to what the
/// policy inspects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListenerGroups {
    pub name: String,
    /// Negotiated groups in the listener's preference order.
    pub groups: Vec<String>,
    /// Bit size of a custom DH parameter file, when one is used.
    pub custom_dh_bits: Option<u32>,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FfdheRule {
    /// A custom DH parameter file is in use at all.
    CustomDhParameters,
    /// Custom DH parameters are below the 2048-bit floor.
    SubFloorDhParameters,
    /// A finite-field group outside the RFC 7919 registry.
    NonRfc7919FfdheGroup,
    /// An FFDHE group is ordered ahead of every ECDHE group.
    FfdhePreferredOverEcdhe,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FfdheFinding {
    pub rule: FfdheRule,
    pub detail: String,
}

/// The RFC 7919 finite-field groups, smallest to largest.
pub const RFC7919_FFDHE: [&str; 5] = [
    "ffdhe2048",
    "ffdhe3072",
    "ffdhe4096",
    "ffdhe6144",
    "ffdhe8192",
];
/// The ECDHE groups this policy prefers.
pub const PREFERRED_ECDHE: [&str; 2] = ["x25519", "secp256r1"];
/// The minimum permitted DH parameter size, in bits.
pub const MIN_DH_BITS: u32 = 2048;

/// Audit one listener's configuration.
#[must_use]
pub fn audit_listener(listener: &ListenerGroups) -> Vec<FfdheFinding> {
    let mut out = Vec::new();
    if let Some(bits) = listener.custom_dh_bits {
        out.push(FfdheFinding {
            rule: FfdheRule::CustomDhParameters,
            detail: format!(
                "{}: custom DH parameters ({bits} bits) are not an RFC 7919 group",
                listener.name
            ),
        });
        if bits < MIN_DH_BITS {
            out.push(FfdheFinding {
                rule: FfdheRule::SubFloorDhParameters,
                detail: format!(
                    "{}: custom DH parameters are {bits} bits, below the {MIN_DH_BITS}-bit floor",
                    listener.name
                ),
            });
        }
    }
    let first_ecdhe = listener
        .groups
        .iter()
        .position(|g| PREFERRED_ECDHE.contains(&g.as_str()));
    for (i, g) in listener.groups.iter().enumerate() {
        let is_ffdhe = g.starts_with("ffdhe") || g.starts_with("dhe");
        if !is_ffdhe {
            continue;
        }
        if !RFC7919_FFDHE.contains(&g.as_str()) {
            out.push(FfdheFinding {
                rule: FfdheRule::NonRfc7919FfdheGroup,
                detail: format!(
                    "{}: group {g} is not an RFC 7919 FFDHE group",
                    listener.name
                ),
            });
        }
        if first_ecdhe.is_none() || i < first_ecdhe.unwrap() {
            out.push(FfdheFinding {
                rule: FfdheRule::FfdhePreferredOverEcdhe,
                detail: format!(
                    "{}: FFDHE group {g} is ordered before any ECDHE group",
                    listener.name
                ),
            });
        }
    }
    out
}

/// Audit every listener; an empty result is a compliant estate.
#[must_use]
pub fn audit_listeners(listeners: &[ListenerGroups]) -> Vec<FfdheFinding> {
    listeners.iter().flat_map(audit_listener).collect()
}
