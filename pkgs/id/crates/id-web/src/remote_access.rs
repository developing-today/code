//! Credentialed remote access for the loopback-only routes (#21543,
//! IDEA-0588, first slice).
//!
//! `/v1/runs` and `/v1/sessions/*` execute and drive local work, so both
//! route families answer loopback clients only today (design #10392
//! §4.7): a non-loopback peer, an unknown peer, or any request carrying
//! a forwarding header is refused with 403 before the body is read.
//! This module is the policy core that lifts that restriction *only*
//! behind an explicit, operator-configured credential policy, while
//! preserving the current behaviour exactly when no policy exists:
//!
//! - **Fail-closed default.** With no [`RemoteAccessPolicy`] configured
//!   (the only state the shipped server can be in until configuration
//!   plumbing lands), [`gate`] admits exactly what the loopback gate
//!   admits — a loopback peer with no forwarding headers — and refuses
//!   everything else. Configuring nothing can never open the routes.
//! - **Challenge proof.** A remote caller presents a [`RemoteProof`]:
//!   an Ed25519 signature, verifiable with `verify_strict`, over a
//!   canonical message binding the key id, the granted scopes, a
//!   caller-chosen nonce, and the issue/expiry window. The proof is
//!   short-lived: a policy caps the window it will accept, so a captured
//!   proof ages out in minutes and cannot be stockpiled.
//! - **Attenuation.** A proof may only claim scopes its key is granted
//!   in the policy, and a key may itself carry an expiry. There is no
//!   way for a proof to widen what its key holds: unknown keys, expired
//!   keys, over-scoped proofs, over-long windows, and bad signatures are
//!   each refused with their own named reason.
//!
//! The gate is a pure decision over (peer locality, forwarding headers,
//! policy, proof, required scope, now); it performs no I/O and reads no
//! clock. Wiring it into the runs/sessions handlers behind server
//! configuration, and issuing proofs from a client command, are the
//! remaining legs of #21543 and are not part of this slice.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};

/// Domain separator for the canonical proof message, versioned so a
/// future proof format cannot be confused with this one.
pub const PROOF_DOMAIN: &str = "id/remote-access/v1";

/// How far ahead of the gate's clock a proof's issue time may be
/// before it counts as not yet valid. Bounds clock skew between the
/// prover and this host without opening a replay window of its own:
/// the proof still dies at its (policy-capped) expiry.
pub const MAX_CLOCK_SKEW_SECS: u64 = 60;

/// One route family a remote credential can be scoped to. Scopes are
/// deliberately coarse — the two families the issue names — so a proof
/// minted for session driving can never run subcommands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RemoteScope {
    /// `POST /v1/runs` and the app-manifest reads beside it.
    Runs,
    /// `/v1/sessions/*` (attach, input, resize, close).
    Sessions,
}

impl RemoteScope {
    /// The wire name of this scope, as it appears in proof messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Runs => "runs",
            Self::Sessions => "sessions",
        }
    }

    /// Parse a wire scope name; anything else is not a scope.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "runs" => Some(Self::Runs),
            "sessions" => Some(Self::Sessions),
            _ => None,
        }
    }
}

/// One key an operator trusts for remote access, and the most it may
/// ever do. A key entry is the ceiling for every proof under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyKey {
    /// The Ed25519 verifying key proofs under this entry must match.
    pub verifying_key: [u8; 32],
    /// The scopes proofs under this key may claim, at most.
    pub scopes: BTreeSet<RemoteScope>,
    /// Unix seconds after which this key stops working, however fresh
    /// the proof. `None` is a key with no scheduled retirement.
    pub expires_at: Option<u64>,
}

/// The operator-configured remote-access policy. Its absence — not an
/// empty policy — is the fail-closed default: [`gate`] treats `None`
/// as "remote access is not configured here".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteAccessPolicy {
    /// Trusted keys by the id a proof names.
    pub keys: BTreeMap<String, PolicyKey>,
    /// The longest proof window (expiry minus issue time, in seconds)
    /// this policy accepts. A proof minted for longer is refused even
    /// if it has not expired yet, so a leaked long-lived proof cannot
    /// be honoured by re-presenting it inside its window.
    pub max_proof_ttl_secs: u64,
}

/// A presented remote-access proof: the signed statement that the
/// holder of `key_id`'s key asked for `scopes` in one short window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteProof {
    /// The policy key id this proof claims.
    pub key_id: String,
    /// The scopes this proof asks the gate to honour.
    pub scopes: BTreeSet<RemoteScope>,
    /// Caller-chosen nonce, bound into the signature so two proofs for
    /// the same window are distinct statements.
    pub nonce: [u8; 16],
    /// Unix seconds the proof was issued at.
    pub issued_at: u64,
    /// Unix seconds the proof stops being usable.
    pub expires_at: u64,
    /// Ed25519 signature over [`RemoteProof::canonical_message`].
    pub signature: [u8; 64],
}

impl RemoteProof {
    /// The exact bytes the signature covers: the domain, then the key
    /// id, the sorted scope names, the nonce, and the window, one per
    /// line. Deterministic for a given proof, so prover and gate can
    /// never disagree about what was signed.
    #[must_use]
    pub fn canonical_message(&self) -> Vec<u8> {
        let scopes = self
            .scopes
            .iter()
            .map(|scope| scope.name())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{PROOF_DOMAIN}\n{}\n{scopes}\n{}\n{}\n{}",
            self.key_id,
            hex_encode(&self.nonce),
            self.issued_at,
            self.expires_at
        )
        .into_bytes()
    }

    /// Mint a proof under `signing_key`. The prover-side counterpart of
    /// the gate's verification, for the client command that will issue
    /// proofs and for tests.
    #[must_use]
    pub fn sign(
        signing_key: &SigningKey,
        key_id: String,
        scopes: BTreeSet<RemoteScope>,
        nonce: [u8; 16],
        issued_at: u64,
        expires_at: u64,
    ) -> Self {
        let mut proof = Self {
            key_id,
            scopes,
            nonce,
            issued_at,
            expires_at,
            signature: [0u8; 64],
        };
        proof.signature = signing_key.sign(&proof.canonical_message()).to_bytes();
        proof
    }
}

/// Why a remote request was refused. Each variant is a distinct,
/// loggable reason; the gate never collapses them into a bare "no".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteDeny {
    /// No policy is configured on this host (the shipped default).
    NoPolicyConfigured,
    /// A policy exists but the request presented no proof.
    NoProofPresented,
    /// The proof names a key the policy does not hold.
    UnknownKey,
    /// The policy key itself has expired.
    KeyExpired,
    /// The proof's window is already over.
    ProofExpired,
    /// The proof's window has not started (beyond the skew allowance).
    ProofNotYetValid,
    /// The proof's window is longer than the policy accepts.
    ProofWindowTooLong,
    /// The proof claims a scope its key is not granted.
    ScopeNotGranted,
    /// The proof does not cover the scope this route requires.
    RequiredScopeMissing,
    /// The signature does not verify under the named key.
    BadSignature,
}

/// The gate's answer for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateDecision {
    /// A local request: loopback peer, no forwarding headers. This is
    /// the only admission that needs no credential, exactly as today.
    Local,
    /// A remote request admitted under `key_id`'s proof.
    Remote {
        /// The policy key the proof verified under.
        key_id: String,
    },
    /// Refused, with the reason.
    Denied(RemoteDeny),
}

/// Decide one request against the loopback rule and, for non-local
/// requests, the remote-access policy.
///
/// Local means what it means today: a loopback peer and no forwarding
/// headers (a same-host proxy connects from loopback, so a forwarded
/// request is never local). Everything else is remote and needs a
/// policy and a proof that verifies for `required` at `now`.
///
/// The checks run cheapest-and-most-structural first, and the signature
/// — the only cryptographic step — is verified last, over the proof
/// exactly as presented: any field a caller tampers with after signing
/// (scope, window, nonce, key id) changes the canonical message and
/// fails verification even when it passes the structural checks.
#[must_use]
pub fn gate(
    peer_is_loopback: bool,
    forwarded: bool,
    policy: Option<&RemoteAccessPolicy>,
    proof: Option<&RemoteProof>,
    required: RemoteScope,
    now: u64,
) -> GateDecision {
    if peer_is_loopback && !forwarded {
        return GateDecision::Local;
    }
    let Some(policy) = policy else {
        return GateDecision::Denied(RemoteDeny::NoPolicyConfigured);
    };
    let Some(proof) = proof else {
        return GateDecision::Denied(RemoteDeny::NoProofPresented);
    };
    let Some(key) = policy.keys.get(&proof.key_id) else {
        return GateDecision::Denied(RemoteDeny::UnknownKey);
    };
    if key.expires_at.is_some_and(|expiry| now >= expiry) {
        return GateDecision::Denied(RemoteDeny::KeyExpired);
    }
    if now >= proof.expires_at {
        return GateDecision::Denied(RemoteDeny::ProofExpired);
    }
    if proof.issued_at > now.saturating_add(MAX_CLOCK_SKEW_SECS) {
        return GateDecision::Denied(RemoteDeny::ProofNotYetValid);
    }
    if proof.expires_at.saturating_sub(proof.issued_at) > policy.max_proof_ttl_secs {
        return GateDecision::Denied(RemoteDeny::ProofWindowTooLong);
    }
    if !proof.scopes.is_subset(&key.scopes) {
        return GateDecision::Denied(RemoteDeny::ScopeNotGranted);
    }
    if !proof.scopes.contains(&required) {
        return GateDecision::Denied(RemoteDeny::RequiredScopeMissing);
    }
    let Ok(verifying_key) = VerifyingKey::from_bytes(&key.verifying_key) else {
        return GateDecision::Denied(RemoteDeny::BadSignature);
    };
    let signature = Signature::from_bytes(&proof.signature);
    if verifying_key
        .verify_strict(&proof.canonical_message(), &signature)
        .is_err()
    {
        return GateDecision::Denied(RemoteDeny::BadSignature);
    }
    GateDecision::Remote {
        key_id: proof.key_id.clone(),
    }
}

/// Lowercase hex, for the nonce line of the canonical message.
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn key_pair(seed: u8) -> (SigningKey, [u8; 32]) {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        let verifying = signing.verifying_key().to_bytes();
        (signing, verifying)
    }

    fn policy(verifying: [u8; 32], scopes: BTreeSet<RemoteScope>) -> RemoteAccessPolicy {
        RemoteAccessPolicy {
            keys: BTreeMap::from([(
                "ops".to_string(),
                PolicyKey {
                    verifying_key: verifying,
                    scopes,
                    expires_at: None,
                },
            )]),
            max_proof_ttl_secs: 300,
        }
    }

    fn both_scopes() -> BTreeSet<RemoteScope> {
        BTreeSet::from([RemoteScope::Runs, RemoteScope::Sessions])
    }

    fn fresh_proof(signing: &SigningKey, scopes: BTreeSet<RemoteScope>) -> RemoteProof {
        RemoteProof::sign(
            signing,
            "ops".to_string(),
            scopes,
            [7u8; 16],
            NOW,
            NOW + 120,
        )
    }

    // The oracle is the issue's contract: loopback-only fail-closed
    // defaults when no remote credential policy is configured.
    #[test]
    fn no_policy_keeps_todays_loopback_only_behaviour() {
        assert_eq!(
            gate(true, false, None, None, RemoteScope::Runs, NOW),
            GateDecision::Local
        );
        for (loopback, forwarded) in [(false, false), (true, true), (false, true)] {
            assert_eq!(
                gate(loopback, forwarded, None, None, RemoteScope::Runs, NOW),
                GateDecision::Denied(RemoteDeny::NoPolicyConfigured),
                "peer loopback={loopback} forwarded={forwarded} must stay refused"
            );
        }
    }

    #[test]
    fn local_requests_need_no_proof_even_with_a_policy() {
        let (_, verifying) = key_pair(1);
        let policy = policy(verifying, both_scopes());
        assert_eq!(
            gate(true, false, Some(&policy), None, RemoteScope::Sessions, NOW),
            GateDecision::Local
        );
    }

    #[test]
    fn valid_proof_admits_a_remote_request() {
        let (signing, verifying) = key_pair(2);
        let policy = policy(verifying, both_scopes());
        let proof = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
        // A forwarded request from a loopback proxy peer is remote, and
        // the same proof admits it: that is the credentialed path.
        assert_eq!(
            gate(
                true,
                true,
                Some(&policy),
                Some(&proof),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
    }

    #[test]
    fn remote_without_proof_or_with_unknown_key_is_refused() {
        let (signing, verifying) = key_pair(3);
        let policy = policy(verifying, both_scopes());
        assert_eq!(
            gate(false, false, Some(&policy), None, RemoteScope::Runs, NOW),
            GateDecision::Denied(RemoteDeny::NoProofPresented)
        );
        let mut proof = fresh_proof(&signing, both_scopes());
        proof.key_id = "intruder".to_string();
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::UnknownKey)
        );
    }

    #[test]
    fn tampered_proof_fails_signature_verification() {
        let (signing, verifying) = key_pair(4);
        let policy = policy(verifying, both_scopes());
        // Widening the window after signing changes the signed message.
        let mut proof = fresh_proof(&signing, both_scopes());
        proof.expires_at += 60;
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::BadSignature)
        );
        // A proof from a different key under the same id is a forgery.
        let (other, _) = key_pair(5);
        let forged = fresh_proof(&other, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&forged),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::BadSignature)
        );
    }

    #[test]
    fn expired_and_unborn_proofs_are_refused() {
        let (signing, verifying) = key_pair(6);
        let policy = policy(verifying, both_scopes());
        let stale = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [1u8; 16],
            NOW - 600,
            NOW - 60,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&stale),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofExpired)
        );
        let future = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [2u8; 16],
            NOW + 3600,
            NOW + 3720,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&future),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofNotYetValid)
        );
    }

    #[test]
    fn over_long_windows_and_expired_keys_are_refused() {
        let (signing, verifying) = key_pair(7);
        let mut policy = policy(verifying, both_scopes());
        let long = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [3u8; 16],
            NOW,
            NOW + 3600,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&long),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofWindowTooLong)
        );
        policy.keys.get_mut("ops").unwrap().expires_at = Some(NOW);
        let proof = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::KeyExpired)
        );
    }

    #[test]
    fn a_proof_cannot_exceed_its_keys_scopes() {
        let (signing, verifying) = key_pair(8);
        // The key is granted sessions only.
        let policy = policy(verifying, BTreeSet::from([RemoteScope::Sessions]));
        // Claiming runs as well is over-scope, however well signed.
        let greedy = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&greedy),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ScopeNotGranted)
        );
        // A sessions-only proof cannot drive the runs route.
        let sessions_only = fresh_proof(&signing, BTreeSet::from([RemoteScope::Sessions]));
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&sessions_only),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::RequiredScopeMissing)
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&sessions_only),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
    }

    #[test]
    fn scope_names_round_trip() {
        for scope in [RemoteScope::Runs, RemoteScope::Sessions] {
            assert_eq!(RemoteScope::parse(scope.name()), Some(scope));
        }
        assert_eq!(RemoteScope::parse("admin"), None);
    }
}
