//! PoC: mutual-concession match attestation on the tic-tac-toe example
//! (#2248, from the #2037 investigation). **Proof of concept only** —
//! nothing here is a production attestation feature, and no production
//! API is built on it without the review round the epic (#2056) requires.
//!
//! The PoC composes the existing primitives — signed chained events
//! ([`id_store::chain`]) and the event store — with two new object shapes,
//! carried as ordinary signed events whose bodies are the JSON objects:
//!
//! - **Genesis agreement** (kind `attestation.genesis`): one event per
//!   player, both signing the identical agreement body
//!   `{game_id, logic_hash, players, witness, objection_window_secs}`,
//!   plus the optional v1 `witness_terms` (omitted when unset).
//!   The witness slot is present and unused in this PoC; the objection
//!   window is a parameter only (objection handling is #2038/#2039).
//! - **Result claim** (kind `attestation.claim`): one event per player
//!   at match end, `{agreement, outcome, final_state_hash, frontiers}`
//!   — the agreement hash it answers, the outcome it asserts, the hash
//!   of the final game state, and both chain frontiers it had seen.
//!
//! A **viewer** ([`compute_state`]) computes the match state from the
//! objects alone: `Proposed` until both players have signed the same
//! genesis and concurred, `Agreed` when both claims concur on outcome
//! and final-state hash, `Disputed` when both claims exist and differ
//! (the wrong-winner negative case can never compute `Agreed`).
//!
//! A malformed agreement is no agreement: the two seats must be two
//! distinct players (#2863, design #2898). [`compute_state`] returns
//! `Proposed` for a duplicate-seat agreement regardless of the genesis
//! and claim set, and [`sign_genesis`] refuses to sign one. Likewise a
//! claim whose outcome is outside the countable shape (`"draw"` or a
//! lowercase 64-character hex id) is dead on arrival, and
//! [`sign_claim`] refuses to sign one (#6441).
//!
//! Reconstruction is admission, not deserialization: derive conclusions from
//! signature-verified authors and compare claims with the selected agreement.
//! Reject, ignore, or dispute inconsistent input according to the API's rules;
//! never silently repair it or let an input's own claims establish authority.
//! New fields and restore paths must be checked against verifier-owned state.

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::{Deserialize, Serialize};

use id_store::chain::{self, ChainExt, Event};

/// The event kind carrying a genesis agreement body.
pub const GENESIS_KIND: &str = "attestation.genesis";

/// The event kind carrying a result claim body.
pub const CLAIM_KIND: &str = "attestation.claim";

/// A player identity: the 32 bytes of its signing key's verifying key,
/// the same bytes the event store uses as an author key.
pub type PlayerId = [u8; 32];

/// The player id of a signing key.
#[must_use]
pub fn player_id(key: &SigningKey) -> PlayerId {
    *key.verifying_key().as_bytes()
}

/// The author of a decoded (signature-verified) event, as a player id.
#[must_use]
pub fn author_id(event: &Event) -> PlayerId {
    *event.header.verifying_key.as_bytes()
}

/// A genesis agreement: both players sign this identical body, each in
/// its own `attestation.genesis` event, before the match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenesisAgreement {
    /// The game being played (for the PoC, the tic-tac-toe example id).
    pub game_id: String,
    /// Hash of the game logic (for the PoC, of the example's `main.roc`).
    pub logic_hash: Hash,
    /// Both players, in seat order.
    pub players: [PlayerId; 2],
    /// The named witness slot. Present per #2037, unused in this PoC:
    /// no witness decision flow exists here.
    pub witness: Option<PlayerId>,
    /// The objection window parameter, in seconds. Present per #2037;
    /// objection handling itself is out of scope (#2038/#2039).
    pub objection_window_secs: u64,
    /// The v1 witness fallback and receipt terms (#2039 phase 5), pinned
    /// before play. Absent from the signed body when `None`, so agreements
    /// signed before phase 5 keep their bytes and their agreement hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness_terms: Option<v1::receipt::WitnessTerms>,
}

impl GenesisAgreement {
    /// The canonical body bytes this agreement is signed over.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the agreement cannot be serialized
    /// (not expected for this shape).
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// The agreement hash a result claim names to answer this genesis.
    ///
    /// # Errors
    ///
    /// As [`GenesisAgreement::body`].
    pub fn agreement_hash(&self) -> Result<Hash, serde_json::Error> {
        Ok(Hash::digest(&self.body()?))
    }

    /// Decodes an agreement from a signed event's body bytes.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the bytes are not an agreement object, or if
    /// they repeat an object key (#8794).
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }
}

/// One player's signed result claim at match end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultClaim {
    /// The hash of the genesis agreement this claim answers.
    pub agreement: Hash,
    /// The outcome the claimant asserts (for the PoC, the winning
    /// player's id as hex, or `"draw"`).
    pub outcome: String,
    /// Hash of the final game state the claimant replayed.
    pub final_state_hash: Hash,
    /// Both chain frontiers the claimant had seen at match end: the
    /// latest event ids of both players' chains.
    pub frontiers: Vec<Hash>,
}

impl ResultClaim {
    /// The canonical body bytes this claim is signed over.
    ///
    /// # Errors
    ///
    /// As [`GenesisAgreement::body`].
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Decodes a claim from a signed event's body bytes.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the bytes are not a claim object, or if they
    /// repeat an object key (#8794).
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }
}

/// The match state a viewer computes from the attestation objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchState {
    /// No complete genesis pair yet, or only one player's claim so far.
    Proposed,
    /// Both players signed the same genesis and their claims concur on
    /// outcome and final-state hash.
    Agreed,
    /// Both players claimed and their claims differ — never `Agreed`.
    Disputed,
}

/// Signs a genesis agreement as an `attestation.genesis` event.
///
/// Refuses a duplicate-seat agreement (both seats the same player): a
/// mutual concession needs two distinct players, so no honest signer
/// should produce one. The viewer ([`compute_state`]) enforces the same
/// invariant on already-signed objects from peers.
///
/// # Errors
///
/// Returns [`SignError::DuplicateSeat`] if both seats name the same
/// player, [`SignError::NotAPlayer`] if the signing key is neither seat
/// (no viewer would ever count its genesis, #6424), a chain error if the
/// extension or backlink is invalid, or a JSON error if the agreement
/// cannot be serialized.
pub fn sign_genesis(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &GenesisAgreement,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    let [first, second] = agreement.players;
    if first == second {
        return Err(SignError::DuplicateSeat);
    }
    let signer = player_id(key);
    if signer != first && signer != second {
        return Err(SignError::NotAPlayer);
    }
    let body = agreement.body()?;
    Ok(chain::sign(
        key,
        seq_num,
        backlink,
        Some(&body),
        ChainExt {
            kind: GENESIS_KIND.to_owned(),
            group: None,
            after,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        },
    )?)
}

/// Signs a result claim as an `attestation.claim` event.
///
/// Returns [`SignError::InvalidOutcome`] if the claim's outcome is
/// outside the shape [`compute_state`] can ever count: it must be
/// exactly `"draw"` or a 64-character lowercase hex player id (#6441).
/// Whether a well-formed hex outcome names a *seated* player is
/// knowable only against the agreement and stays `compute_state`'s
/// call, so any well-formed hex signs here.
///
/// The claim is checked against the `agreement` it answers: the signing
/// key must be one of the agreement's players, since [`compute_state`]
/// ignores claims from non-players (#6424).
///
/// # Errors
///
/// As [`sign_genesis`] for the chain and JSON cases, plus
/// [`SignError::InvalidOutcome`] above, [`SignError::AgreementMismatch`]
/// if the claim does not answer `agreement`, and
/// [`SignError::NotAPlayer`] if the signing key is not one of its players.
pub fn sign_claim(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &GenesisAgreement,
    claim: &ResultClaim,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    if claim.agreement != agreement.agreement_hash()? {
        return Err(SignError::AgreementMismatch);
    }
    if !agreement.players.contains(&player_id(key)) {
        return Err(SignError::NotAPlayer);
    }
    sign_claim_unchecked(key, seq_num, backlink, claim, after)
}

/// Signs a claim without checking the signer against an agreement; the
/// outcome shape is still checked. Crate-private so only tests can
/// build claims the viewer must ignore (the `sign_unchecked` pattern of
/// the artifact module).
pub(crate) fn sign_claim_unchecked(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    claim: &ResultClaim,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    let outcome = claim.outcome.as_str();
    let well_formed = outcome == "draw"
        || (outcome.len() == 64
            && outcome
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
    if !well_formed {
        return Err(SignError::InvalidOutcome);
    }
    let body = claim.body()?;
    Ok(chain::sign(
        key,
        seq_num,
        backlink,
        Some(&body),
        ChainExt {
            kind: CLAIM_KIND.to_owned(),
            group: None,
            after,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        },
    )?)
}

/// Computes the match state from the objects alone.
///
/// `genesis` pairs each genesis event's verified author with the
/// agreement decoded from its body; `claims` pairs each claim event's
/// verified author with its decoded claim. The caller obtains authors
/// from decoded events ([`author_id`]) — [`chain::decode`] has already
/// verified every signature before this function sees an object.
///
/// Rules: without both players signing the *identical* agreement the
/// match is `Proposed`. An agreement whose two seats name the same player
/// is malformed and is also `Proposed`, whatever the genesis and claim
/// set: a self-match is not a mutual concession (#2863). With a complete
/// genesis, one claim is still `Proposed`; two claims (one per player)
/// that concur on outcome and final-state hash are `Agreed`; two claims
/// that differ in either are `Disputed`. A claim's position is defined by
/// its `agreement`, `outcome`, and `final_state_hash`; `frontiers` are
/// observation evidence and do not distinguish positions. A player
/// claiming twice at different positions is a fork and computes
/// `Disputed`, never `Agreed`. Claims answering a different agreement,
/// from non-players, or with an outcome other than `"draw"` or a seated
/// player's lowercase 64-character hex id are ignored.
#[must_use]
pub fn compute_state(
    agreement: &GenesisAgreement,
    genesis: &[(PlayerId, GenesisAgreement)],
    claims: &[(PlayerId, ResultClaim)],
) -> MatchState {
    let [first, second] = agreement.players;
    if first == second {
        return MatchState::Proposed;
    }
    let genesis_ok = agreement.players.iter().all(|player| {
        genesis
            .iter()
            .any(|(author, signed)| author == player && signed == agreement)
    });
    if !genesis_ok {
        return MatchState::Proposed;
    }
    let Ok(agreement_hash) = agreement.agreement_hash() else {
        return MatchState::Proposed;
    };
    let player_outcomes = agreement.players.map(|player| {
        player
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    });
    let mut per_player: [Option<&ResultClaim>; 2] = [None, None];
    for (index, player) in agreement.players.iter().enumerate() {
        for (author, claim) in claims {
            let valid_outcome = claim.outcome == "draw"
                || player_outcomes
                    .iter()
                    .any(|player_outcome| player_outcome == &claim.outcome);
            if author == player && claim.agreement == agreement_hash && valid_outcome {
                match per_player[index] {
                    None => per_player[index] = Some(claim),
                    Some(first)
                        if first.agreement != claim.agreement
                            || first.outcome != claim.outcome
                            || first.final_state_hash != claim.final_state_hash =>
                    {
                        return MatchState::Disputed;
                    }
                    Some(_) => {}
                }
            }
        }
    }
    match (per_player[0], per_player[1]) {
        (Some(a), Some(b)) => {
            if a.outcome == b.outcome && a.final_state_hash == b.final_state_hash {
                MatchState::Agreed
            } else {
                MatchState::Disputed
            }
        }
        _ => MatchState::Proposed,
    }
}

/// A signing failure: the object would not serialize, the chain
/// refused the event, the object names the same player in both seats,
/// or the signer is not a player of the agreement.
#[derive(Debug)]
pub enum SignError {
    /// The object would not serialize to its canonical body.
    Json(serde_json::Error),
    /// The chain refused the event (extension or backlink rules).
    Chain(chain::ChainError),
    /// Both seats of the agreement name the same player (#2863).
    DuplicateSeat,
    /// The claim's outcome is neither `"draw"` nor a 64-character
    /// lowercase hex player id, so no view could ever count it (#6441).
    InvalidOutcome,
    /// The signing key is not one of the agreement's two players, so no
    /// view would ever count the object (#6424).
    NotAPlayer,
    /// The claim names a different agreement than the one it was
    /// checked against.
    AgreementMismatch,
}

impl From<serde_json::Error> for SignError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl From<chain::ChainError> for SignError {
    fn from(err: chain::ChainError) -> Self {
        Self::Chain(err)
    }
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(err) => write!(f, "attestation object would not serialize: {err}"),
            Self::Chain(err) => write!(f, "chain refused the attestation event: {err:?}"),
            Self::DuplicateSeat => {
                write!(f, "both seats of the agreement name the same player")
            }
            Self::NotAPlayer => {
                write!(f, "signing key is not one of the agreement's players")
            }
            Self::AgreementMismatch => {
                write!(f, "claim does not answer the given agreement")
            }
            Self::InvalidOutcome => {
                write!(
                    f,
                    "claim outcome is neither \"draw\" nor a 64-character lowercase hex player id"
                )
            }
        }
    }
}

impl std::error::Error for SignError {}

/// Versioned match-attestation objects and reducer policy.
pub mod v1;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{GenesisAgreement, ResultClaim};
    use p2panda_core::Hash;

    fn repeated(prefix: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = prefix.to_vec();
        out.extend_from_slice(&body[1..]);
        out
    }

    /// #8794: a signed agreement or claim body with a repeated key is refused
    /// by name instead of collapsing to its last value.
    #[test]
    fn bodies_with_a_repeated_key_are_refused_by_name() {
        let agreement = GenesisAgreement {
            game_id: "ttt".to_owned(),
            logic_hash: Hash::digest(b"logic"),
            players: [[1; 32], [2; 32]],
            witness: None,
            objection_window_secs: 60,
            witness_terms: None,
        };
        let body = agreement.body().unwrap();
        assert_eq!(GenesisAgreement::from_body(&body).unwrap(), agreement);
        let error =
            GenesisAgreement::from_body(&repeated(br#"{"game_id":"other","#, &body)).unwrap_err();
        assert!(error.to_string().contains(r#""game_id""#), "{error}");

        let claim = ResultClaim {
            agreement: Hash::digest(b"agreement"),
            outcome: "draw".to_owned(),
            final_state_hash: Hash::digest(b"state"),
            frontiers: Vec::new(),
        };
        let body = claim.body().unwrap();
        assert_eq!(ResultClaim::from_body(&body).unwrap(), claim);
        let error = ResultClaim::from_body(&repeated(br#"{"outcome":"win","#, &body)).unwrap_err();
        assert!(error.to_string().contains(r#""outcome""#), "{error}");
    }

    #[test]
    fn bodies_with_unknown_fields_are_refused() {
        let agreement = GenesisAgreement {
            game_id: "ttt".to_owned(),
            logic_hash: Hash::digest(b"logic"),
            players: [[1; 32], [2; 32]],
            witness: None,
            objection_window_secs: 60,
            witness_terms: None,
        };
        let mut ag_val: serde_json::Value = serde_json::to_value(&agreement).unwrap();
        ag_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        let ag_bytes = serde_json::to_vec(&ag_val).unwrap();
        assert!(GenesisAgreement::from_body(&ag_bytes).is_err());

        let claim = ResultClaim {
            agreement: Hash::digest(b"agreement"),
            outcome: "draw".to_owned(),
            final_state_hash: Hash::digest(b"state"),
            frontiers: Vec::new(),
        };
        let mut cl_val: serde_json::Value = serde_json::to_value(&claim).unwrap();
        cl_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!("bad"));
        let cl_bytes = serde_json::to_vec(&cl_val).unwrap();
        assert!(ResultClaim::from_body(&cl_bytes).is_err());
    }
}
