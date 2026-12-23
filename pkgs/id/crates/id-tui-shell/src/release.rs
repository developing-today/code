//! Release preflight for the TUI's join (#19253, #20452).
//!
//! A host with an active module admits only joins that name it. The
//! browser shell fetches the active release proof over HTTP and
//! verifies it before it opens a join socket; the TUI does the same
//! over its own session stream: an `info` query answers with the
//! world's `module_info`, and [`verify_module_info`] checks that
//! reply before the join on the same stream names the identity.
//!
//! The checks themselves are shared with the other Rust clients:
//! [`verify_active_release`] applies the rules the browser shell
//! applies (a signed bundle whose publisher the host's trust list
//! verified, signatures that verify, and one module and one author
//! named throughout). This module reads the reply frame around them.
//!
//! The join then carries the module hash and the release identity
//! (the SHA-256 of the signed manifest), and the host rechecks both
//! atomically with admission, so a release that changes between the
//! query and the join refuses the join.
//!
//! A world with no active module needs no identity. A module that
//! did not come from a verified signed release is refused here; the
//! binary's `--module-hash` flag is the explicit way to trust one.

use id::commands::world::TicketRelease;
use id::release_preflight::{UnverifiedRelease, verify_active_release};
use id::world::ModuleProvenance;
use serde_json::Value;

use crate::frames::ModuleIdentity;

/// A release the preflight verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRelease {
    /// The identity to bind the join to.
    pub identity: ModuleIdentity,
    /// The publisher's Ed25519 public key, lower-case hex.
    pub publisher: String,
}

impl VerifiedRelease {
    /// The verified active module's content hash.
    #[must_use]
    pub fn module_hash(&self) -> &str {
        &self.identity.module_hash
    }

    /// The verified signed manifest SHA-256 identity, if present.
    #[must_use]
    pub fn release_identity(&self) -> Option<&str> {
        self.identity.release_identity.as_deref()
    }

    /// Whether this verified release matches all three expectations carried in a ticket.
    #[must_use]
    pub fn matches_ticket(&self, ticket: &TicketRelease) -> bool {
        self.identity.module_hash == ticket.module_hash
            && self.identity.release_identity.as_deref() == Some(ticket.release_identity.as_str())
            && self.publisher == ticket.publisher
    }
}

/// Why the preflight refused to bind a join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseError {
    /// The reply was not a well-formed `module_info` frame, or the
    /// host refused the query.
    Reply(String),
    /// The active module has no verifiable signed release.
    Unverified(String),
}

impl std::fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reply(why) => write!(f, "release preflight failed: {why}"),
            Self::Unverified(why) => write!(f, "release unavailable: {why}"),
        }
    }
}

impl std::error::Error for ReleaseError {}

impl ReleaseError {
    /// Whether preflight failed due to a malformed or refused `module_info` reply.
    #[must_use]
    pub const fn is_reply_error(&self) -> bool {
        matches!(self, Self::Reply(_))
    }

    /// Whether preflight failed because the active module lacked a verifiable signed release.
    #[must_use]
    pub const fn is_unverified(&self) -> bool {
        matches!(self, Self::Unverified(_))
    }
}

/// Verify the connected host before using an invitation to join.
/// Only a signed release matching all four expectations is admissible.
/// Return no host payload in the refusal, including any reflected secret.
#[must_use]
pub fn verify_ticket(
    frame: &Value,
    world: &str,
    ticket: &TicketRelease,
) -> Option<VerifiedRelease> {
    if world.trim().is_empty()
        || ticket.module_hash.trim().is_empty()
        || ticket.release_identity.trim().is_empty()
        || ticket.publisher.trim().is_empty()
    {
        return None;
    }
    if frame["world_id"].as_str() != Some(world) {
        return None;
    }
    let release = verify_module_info(frame).ok()??;
    release.matches_ticket(ticket).then_some(release)
}

/// Check a host's `module_info` reply and return the release to bind
/// the join to: `None` when the world has no active module.
///
/// # Errors
///
/// [`ReleaseError::Reply`] for an error frame or a malformed reply;
/// [`ReleaseError::Unverified`] when the active module is not a signed
/// release the host's trust list verified, or any signature or
/// identity check fails.
pub fn verify_module_info(frame: &Value) -> Result<Option<VerifiedRelease>, ReleaseError> {
    match frame["type"].as_str() {
        Some("module_info") => {}
        Some("error") => {
            return Err(ReleaseError::Reply(format!(
                "the host refused the query: {}",
                crate::present::escape_free(frame["message"].as_str().unwrap_or("no message"))
            )));
        }
        _ => {
            return Err(ReleaseError::Reply(
                "the host did not answer with module_info".to_owned(),
            ));
        }
    }
    let Some(module_hash) = frame["active_module_hash"].as_str() else {
        if frame["active_module_hash"].is_null() {
            if !frame["active_module_provenance"].is_null() {
                return Err(ReleaseError::Reply(
                    "active_module_provenance present without active_module_hash".to_owned(),
                ));
            }
            return Ok(None);
        }
        return Err(ReleaseError::Reply(
            "active_module_hash is not a string".to_owned(),
        ));
    };
    if frame["active_module_provenance"].is_null() {
        return Err(ReleaseError::Unverified(
            "the active module has no recorded provenance".to_owned(),
        ));
    }
    let provenance: ModuleProvenance =
        serde_json::from_value(frame["active_module_provenance"].clone()).map_err(|_| {
            ReleaseError::Unverified("the module provenance is malformed".to_owned())
        })?;
    let release = verify_active_release(module_hash, Some(&provenance))
        .map_err(|UnverifiedRelease(why)| ReleaseError::Unverified(why))?;
    Ok(Some(VerifiedRelease {
        identity: ModuleIdentity {
            module_hash: release.module_hash,
            release_identity: Some(release.release_identity),
        },
        publisher: release.publisher,
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use id::commands::world::TicketRelease;

    use crate::frames::ModuleIdentity;
    use super::{ReleaseError, VerifiedRelease, verify_module_info};

    const HASH: &str = "ab";

    /// A `module_info` reply whose bundle provenance stops short of a
    /// signature check, for the branches before it.
    fn reply(build: &Value) -> Value {
        json!({
            "type": "module_info",
            "world_id": "w",
            "current_sequence": 3,
            "active_module_hash": HASH,
            "active_module_provenance": {"origin": "bundle", "build": build},
        })
    }

    fn build() -> Value {
        json!({
            "schema_version": 1,
            "program": {"author": "aa", "name": "p", "version": 1, "content_hash": HASH},
            "abi": {"family": "plaza", "version": 1},
            "lineage": [],
            "bundle_signature": "00",
            "release_manifest": "{}",
            "release_proof_signature": "00",
            "publisher_trust": {"basis": "signature_verified", "publisher": "aa"},
        })
    }

    fn unverified(frame: &Value) -> String {
        match verify_module_info(frame) {
            Err(ReleaseError::Unverified(why)) => why,
            other => panic!("expected an unverified release, got {other:?}"),
        }
    }

    fn reply_error(frame: &Value) -> String {
        match verify_module_info(frame) {
            Err(ReleaseError::Reply(why)) => why,
            other => panic!("expected a reply error, got {other:?}"),
        }
    }

    #[test]
    fn a_world_with_no_active_module_needs_no_identity() {
        let absent = json!({"type": "module_info", "world_id": "w", "current_sequence": 0});
        assert_eq!(verify_module_info(&absent), Ok(None));
        let null = json!({"type": "module_info", "active_module_hash": null});
        assert_eq!(verify_module_info(&null), Ok(None));
    }

    #[test]
    fn errors_and_other_frames_are_reply_errors() {
        let refused = reply_error(&json!({"type": "error", "message": "admin denied"}));
        assert!(refused.contains("admin denied"), "{refused}");
        let silent = reply_error(&json!({"type": "error"}));
        assert!(silent.contains("no message"), "{silent}");
        assert!(reply_error(&json!({"type": "snapshot"})).contains("module_info"));
        assert!(reply_error(&json!({})).contains("module_info"));
        let numeric = json!({"type": "module_info", "active_module_hash": 7});
        assert!(reply_error(&numeric).contains("not a string"));
    }

    #[test]
    fn a_module_without_a_recorded_bundle_release_is_unverified() {
        let mut frame = reply(&build());
        frame["active_module_provenance"] = Value::Null;
        assert!(unverified(&frame).contains("no recorded provenance"));
        frame["active_module_provenance"] = json!({"origin": "bundle", "build": 7});
        assert!(unverified(&frame).contains("malformed"));
        frame["active_module_provenance"] = json!({"origin": "artifact"});
        assert!(unverified(&frame).contains("not a signed program bundle"));
    }

    #[test]
    fn a_bundle_the_trust_list_did_not_verify_is_unverified() {
        let mut missing = build();
        missing.as_object_mut().unwrap().remove("publisher_trust");
        assert!(unverified(&reply(&missing)).contains("no publisher trust decision"));
        for basis in ["no_trust_list", "server_compiled"] {
            let mut untrusted = build();
            untrusted["publisher_trust"]["basis"] = json!(basis);
            assert!(
                unverified(&reply(&untrusted)).contains("trust list"),
                "{basis}"
            );
        }
    }

    #[test]
    fn a_bundle_without_a_release_declaration_is_unverified() {
        for field in ["release_manifest", "release_proof_signature"] {
            let mut bare = build();
            bare.as_object_mut().unwrap().remove(field);
            assert!(
                unverified(&reply(&bare)).contains("declaration is missing"),
                "{field}"
            );
        }
    }

    #[test]
    fn a_release_whose_signatures_do_not_verify_is_unverified() {
        assert!(unverified(&reply(&build())).starts_with("the release does not verify"));
    }

    #[test]
    fn the_errors_say_which_step_failed() {
        assert_eq!(
            ReleaseError::Reply("x".to_owned()).to_string(),
            "release preflight failed: x"
        );
        assert_eq!(
            ReleaseError::Unverified("y".to_owned()).to_string(),
            "release unavailable: y"
        );
        assert!(ReleaseError::Reply("x".to_owned()).is_reply_error());
        assert!(!ReleaseError::Reply("x".to_owned()).is_unverified());
        assert!(ReleaseError::Unverified("y".to_owned()).is_unverified());
        assert!(!ReleaseError::Unverified("y".to_owned()).is_reply_error());
    }

    #[test]
    fn verified_release_helpers_match_ticket_expectations() {
        let release = VerifiedRelease {
            identity: ModuleIdentity {
                module_hash: "aa".to_owned(),
                release_identity: Some("bb".to_owned()),
            },
            publisher: "cc".to_owned(),
        };
        assert_eq!(release.module_hash(), "aa");
        assert_eq!(release.release_identity(), Some("bb"));

        let matching = TicketRelease {
            module_hash: "aa".to_owned(),
            release_identity: "bb".to_owned(),
            publisher: "cc".to_owned(),
        };
        assert!(release.matches_ticket(&matching));

        let wrong_publisher = TicketRelease {
            publisher: "dd".to_owned(),
            ..matching.clone()
        };
        assert!(!release.matches_ticket(&wrong_publisher));

        let wrong_hash = TicketRelease {
            module_hash: "ff".to_owned(),
            ..matching
        };
        assert!(!release.matches_ticket(&wrong_hash));
    }

    #[test]
    fn provenance_without_active_module_hash_is_a_reply_error() {
        let frame = json!({
            "type": "module_info",
            "active_module_hash": null,
            "active_module_provenance": build(),
        });
        assert!(matches!(
            verify_module_info(&frame),
            Err(ReleaseError::Reply(msg)) if msg.contains("active_module_provenance")
        ));
    }

    #[test]
    fn verify_ticket_rejects_empty_or_whitespace_expectations() {
        let frame = json!({
            "type": "module_info",
            "world_id": "lobby",
            "active_module_hash": null,
            "active_module_provenance": null,
        });
        let empty_world = TicketRelease {
            module_hash: "a".repeat(64),
            release_identity: "rel-1".to_owned(),
            publisher: "pub-1".to_owned(),
        };
        assert!(verify_ticket(&frame, "   ", &empty_world).is_none());

        let blank_publisher = TicketRelease {
            module_hash: "a".repeat(64),
            release_identity: "rel-1".to_owned(),
            publisher: " ".to_owned(),
        };
        assert!(verify_ticket(&frame, "lobby", &blank_publisher).is_none());
    }

    #[test]
    fn provenance_without_active_module_hash_is_a_reply_error() {
        let frame = json!({
            "type": "module_info",
            "active_module_hash": null,
            "active_module_provenance": build(),
        });
        assert!(matches!(
            verify_module_info(&frame),
            Err(ReleaseError::Reply(msg)) if msg.contains("active_module_provenance")
        ));
    }

    #[test]
    fn verify_ticket_rejects_empty_or_whitespace_expectations() {
        let frame = json!({
            "type": "module_info",
            "world_id": "lobby",
            "active_module_hash": null,
            "active_module_provenance": null,
        });
        let empty_world = TicketRelease {
            module_hash: "a".repeat(64),
            release_identity: "rel-1".to_owned(),
            publisher: "pub-1".to_owned(),
        };
        assert!(verify_ticket(&frame, "   ", &empty_world).is_none());

        let blank_publisher = TicketRelease {
            module_hash: "a".repeat(64),
            release_identity: "rel-1".to_owned(),
            publisher: " ".to_owned(),
        };
        assert!(verify_ticket(&frame, "lobby", &blank_publisher).is_none());
    }
}
