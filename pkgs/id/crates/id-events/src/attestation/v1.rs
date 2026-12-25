//! Versioned v1 attestation event objects and registry counting policy.
//!
//! This module keeps the original mutual-concession PoC API stable while
//! defining the additional signed objects used by the v1 reducer.

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::{Deserialize, Serialize};

use super::{GenesisAgreement, PlayerId, SignError, player_id};
use id_store::chain::{self, ChainExt, Event};

pub const VERSION: u8 = 1;
pub const WITNESS_DECISION_KIND: &str = "attestation.witness_decision";
pub const OBJECTION_KIND: &str = "attestation.objection";

/// The frozen audit-report object schema and its honest-scope rules.
pub mod audit;
/// Witness fallback terms, independent receipts and closure (#2039 phase 5).
pub mod receipt;
/// The v1 reducer: claim, concession, witness and dispute states with
/// evidence-dependency and fork recomputation.
pub mod reducer;
/// Registry handoff: report standings and the opt-in `audit-resolved`
/// basis (#2039 phase 6).
pub mod registry;
/// Rebuildable match tracking view over synced evidence (#2039 phase 7).
pub mod tracking;

/// Evidence a named witness considered when issuing a decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WitnessEvidence {
    /// Both player claims and both submitted logs were available.
    Complete {
        claim_a: Hash,
        claim_b: Hash,
        log_hash_a: Hash,
        log_hash_b: Hash,
    },
    /// One player did not submit by the pre-agreed deadline. The referenced
    /// non-receipt statement is evidence, not a substitute for the agreement's
    /// submission rule or a proof of receipt time.
    Partial {
        received: Vec<Hash>,
        missing_from: PlayerId,
        deadline_secs: u64,
        non_receipt_statement: Hash,
    },
}

/// A witness's signed decision for one agreement and pinned logic version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WitnessDecision {
    pub version: u8,
    pub agreement: Hash,
    pub logic_hash: Hash,
    pub outcome: String,
    pub evidence: WitnessEvidence,
}

impl WitnessDecision {
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Decodes a witness decision from a signed event's body bytes, refusing
    /// repeated JSON object keys (#8794).
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }
}

/// A signed objection. It appends evidence and never edits the target object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objection {
    pub version: u8,
    pub target: Hash,
    pub grounds: String,
    pub author_frontier: Vec<Hash>,
}

impl Objection {
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Decodes an objection from a signed event's body bytes, refusing
    /// repeated JSON object keys (#8794).
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }
}

/// Signs a witness decision, refusing witness-shopping and stale agreement
/// or logic references before creating the signed event. The signer must be
/// the genesis-named witness or, under valid [`receipt::WitnessTerms`], the
/// pre-named fallback.
pub fn sign_witness_decision(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &GenesisAgreement,
    decision: &WitnessDecision,
    after: Vec<Hash>,
) -> Result<Event, V1SignError> {
    if let Some(terms) = &agreement.witness_terms {
        terms
            .validate(agreement)
            .map_err(V1SignError::InvalidTerms)?;
    }
    if !receipt::WitnessTerms::may_decide(agreement, &player_id(key)) {
        return Err(V1SignError::NotNamedWitness);
    }
    if decision.version != VERSION || decision.agreement != agreement.agreement_hash()? {
        return Err(V1SignError::WrongAgreement);
    }
    if decision.logic_hash != agreement.logic_hash {
        return Err(V1SignError::WrongLogic);
    }
    sign_body(
        key,
        seq_num,
        backlink,
        decision.body()?,
        WITNESS_DECISION_KIND,
        after,
    )
    .map_err(V1SignError::from)
}

/// Signs an append-only objection from either seated player. Objections are
/// evaluated against the agreed policy and evidence graph by the reducer.
pub fn sign_objection(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    agreement: &GenesisAgreement,
    objection: &Objection,
    after: Vec<Hash>,
) -> Result<Event, V1SignError> {
    if !agreement.players.contains(&player_id(key)) {
        return Err(V1SignError::NotPlayer);
    }
    if objection.version != VERSION {
        return Err(V1SignError::WrongAgreement);
    }
    sign_body(
        key,
        seq_num,
        backlink,
        objection.body()?,
        OBJECTION_KIND,
        after,
    )
    .map_err(V1SignError::from)
}

fn sign_body(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    body: Vec<u8>,
    kind: &str,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    Ok(chain::sign(
        key,
        seq_num,
        backlink,
        Some(&body),
        ChainExt {
            kind: kind.to_owned(),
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

/// A reducer result ([`reducer::reduce`]). `Agreed` is a mutual concession,
/// `Witnessed` is witnessed-unopposed, `Disputed` holds any contradiction or
/// objection, and `Void` means the evidence graph references forked history.
/// `Final` is a witnessed result whose objection window an independent
/// receipt issuer has provably closed (#2039 phase 5): without that receipt
/// evidence no state is protocol-final.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum V1MatchState {
    Proposed,
    Agreed,
    Final,
    Witnessed,
    Disputed,
    Void,
}

/// Registry-local policy: this projects signed state into a count and has no
/// authority to modify the match or its signed objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CountingPolicy {
    pub accepted_states: Vec<V1MatchState>,
    pub accepted_witnesses: Vec<PlayerId>,
    pub accepted_logic_hashes: Vec<Hash>,
}

impl CountingPolicy {
    #[must_use]
    pub fn counts(&self, agreement: &GenesisAgreement, state: V1MatchState) -> bool {
        self.accepted_states.contains(&state)
            && (self.accepted_logic_hashes.is_empty()
                || self.accepted_logic_hashes.contains(&agreement.logic_hash))
            && agreement
                .witness
                .map_or(true, |witness| self.accepted_witnesses.contains(&witness))
    }
}

#[derive(Debug)]
pub enum V1SignError {
    Sign(SignError),
    Json(serde_json::Error),
    NotNamedWitness,
    NotPlayer,
    WrongAgreement,
    WrongLogic,
    NotReceiptIssuer,
    InvalidTerms(receipt::TermsError),
    InvalidAudit(audit::AuditReportError),
    WrongRole,
}

impl From<SignError> for V1SignError {
    fn from(error: SignError) -> Self {
        Self::Sign(error)
    }
}

impl From<serde_json::Error> for V1SignError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl std::fmt::Display for V1SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sign(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "attestation v1 object would not serialize: {error}"),
            Self::NotNamedWitness => {
                write!(
                    f,
                    "only the witness or fallback named in genesis may issue a decision"
                )
            }
            Self::NotPlayer => write!(f, "only a seated player may object"),
            Self::WrongAgreement => write!(
                f,
                "attestation v1 object names the wrong agreement or version"
            ),
            Self::WrongLogic => write!(
                f,
                "witness decision names logic other than the genesis-pinned logic"
            ),
            Self::NotReceiptIssuer => write!(
                f,
                "only the receipt issuer named in genesis may sign receipts and closures"
            ),
            Self::InvalidTerms(error) => write!(f, "unusable witness terms: {error}"),
            Self::InvalidAudit(error) => write!(f, "audit report breaks the v1 rules: {error}"),
            Self::WrongRole => write!(
                f,
                "the signer cannot hold the auditor role the report claims"
            ),
        }
    }
}

impl std::error::Error for V1SignError {}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{
        CountingPolicy, GenesisAgreement, Objection, V1MatchState, VERSION, WitnessDecision,
        WitnessEvidence,
    };
    use p2panda_core::Hash;

    fn repeated(prefix: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = prefix.to_vec();
        out.extend_from_slice(&body[1..]);
        out
    }

    #[test]
    fn witness_decision_from_body_refuses_duplicate_keys() {
        let decision = WitnessDecision {
            version: VERSION,
            agreement: Hash::digest(b"agreement"),
            logic_hash: Hash::digest(b"logic"),
            outcome: "draw".to_owned(),
            evidence: WitnessEvidence::Complete {
                claim_a: Hash::digest(b"claim-a"),
                claim_b: Hash::digest(b"claim-b"),
                log_hash_a: Hash::digest(b"log-a"),
                log_hash_b: Hash::digest(b"log-b"),
            },
        };
        let body = decision.body().unwrap();
        assert_eq!(WitnessDecision::from_body(&body).unwrap(), decision);

        let err =
            WitnessDecision::from_body(&repeated(br#"{"outcome":"other","#, &body)).unwrap_err();
        assert!(err.to_string().contains(r#""outcome""#), "{err}");

        let err_version =
            WitnessDecision::from_body(&repeated(br#"{"version":99,"#, &body)).unwrap_err();
        assert!(
            err_version.to_string().contains(r#""version""#),
            "{err_version}"
        );
    }

    #[test]
    fn objection_from_body_refuses_duplicate_keys() {
        let objection = Objection {
            version: VERSION,
            target: Hash::digest(b"decision"),
            grounds: "forged log".to_owned(),
            author_frontier: vec![Hash::digest(b"head")],
        };
        let body = objection.body().unwrap();
        assert_eq!(Objection::from_body(&body).unwrap(), objection);

        let err = Objection::from_body(&repeated(br#"{"grounds":"other","#, &body)).unwrap_err();
        assert!(err.to_string().contains(r#""grounds""#), "{err}");

        let err_version = Objection::from_body(&repeated(br#"{"version":2,"#, &body)).unwrap_err();
        assert!(
            err_version.to_string().contains(r#""version""#),
            "{err_version}"
        );
    }

    #[test]
    fn counting_policy_fails_closed_on_unaccepted_state_logic_or_witness() {
        let logic = Hash::digest(b"logic-v1");
        let witness = [7u8; 32];
        let agreement = GenesisAgreement {
            game_id: "ttt".to_owned(),
            logic_hash: logic,
            players: [[1; 32], [2; 32]],
            witness: Some(witness),
            objection_window_secs: 60,
            witness_terms: None,
        };
        let policy = CountingPolicy {
            accepted_states: vec![V1MatchState::Final],
            accepted_witnesses: vec![witness],
            accepted_logic_hashes: vec![logic],
        };

        assert!(policy.counts(&agreement, V1MatchState::Final));
        assert!(!policy.counts(&agreement, V1MatchState::Witnessed));
        assert!(!policy.counts(&agreement, V1MatchState::Disputed));

        let wrong_witness = GenesisAgreement {
            witness: Some([8u8; 32]),
            ..agreement.clone()
        };
        assert!(!policy.counts(&wrong_witness, V1MatchState::Final));

        let wrong_logic = GenesisAgreement {
            logic_hash: Hash::digest(b"logic-v2"),
            ..agreement
        };
        assert!(!policy.counts(&wrong_logic, V1MatchState::Final));
    }

    #[test]
    fn v1_decision_evidence_and_objection_reject_unknown_fields() {
        let decision = WitnessDecision {
            version: VERSION,
            agreement: Hash::digest(b"agreement"),
            logic_hash: Hash::digest(b"logic"),
            outcome: "draw".to_owned(),
            evidence: WitnessEvidence::Complete {
                claim_a: Hash::digest(b"claim-a"),
                claim_b: Hash::digest(b"claim-b"),
                log_hash_a: Hash::digest(b"log-a"),
                log_hash_b: Hash::digest(b"log-b"),
            },
        };
        let mut dec_val: serde_json::Value = serde_json::to_value(&decision).unwrap();
        dec_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        let dec_bytes = serde_json::to_vec(&dec_val).unwrap();
        assert!(WitnessDecision::from_body(&dec_bytes).is_err());

        let mut ev_val: serde_json::Value = serde_json::to_value(&decision).unwrap();
        ev_val
            .get_mut("evidence")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        let ev_bytes = serde_json::to_vec(&ev_val).unwrap();
        assert!(WitnessDecision::from_body(&ev_bytes).is_err());

        let objection = Objection {
            version: VERSION,
            target: Hash::digest(b"decision"),
            grounds: "mismatch".to_owned(),
            author_frontier: vec![Hash::digest(b"head")],
        };
        let mut obj_val: serde_json::Value = serde_json::to_value(&objection).unwrap();
        obj_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!("x"));
        let obj_bytes = serde_json::to_vec(&obj_val).unwrap();
        assert!(Objection::from_body(&obj_bytes).is_err());
    }
}
