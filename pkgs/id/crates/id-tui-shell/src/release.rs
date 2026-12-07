//! Release preflight for the TUI's join (#19253, #20452).
//!
//! A host with an active module admits only joins that name it. The
//! browser shell fetches the active release proof over HTTP and
//! verifies it before it opens a join socket; the TUI does the same
//! over its own session stream: an `info` query answers with the
//! world's `module_info`, and [`verify_module_info`] checks that
//! reply before the join on the same stream names the identity.
//!
//! What is checked, the same rules the browser shell applies:
//!
//! - the active module came from a signed program bundle whose
//!   publisher the host's trust list verified;
//! - the bundle signature and the release proof signature verify
//!   under the manifest's author key, and the capability release
//!   declaration matches its inputs ([`BundleRecord::verify`]);
//! - the manifest, the program identity, the publisher and the host's
//!   active module hash all name the same module and the same author.
//!
//! The join then carries the module hash and the release identity
//! (the SHA-256 of the signed manifest), and the host rechecks both
//! atomically with admission, so a release that changes between the
//! query and the join refuses the join.
//!
//! A world with no active module needs no identity. A module that
//! did not come from a verified signed release is refused here; the
//! binary's `--module-hash` flag is the explicit way to trust one.

use id::program_bundle::{BundleRecord, release_manifest_identity};
use id::world::{ModuleProvenance, TrustBasis};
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
                frame["message"].as_str().unwrap_or("no message")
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
            return Ok(None);
        }
        return Err(ReleaseError::Reply(
            "active_module_hash is not a string".to_owned(),
        ));
    };
    let unverified = |why: &str| ReleaseError::Unverified(why.to_owned());
    if frame["active_module_provenance"].is_null() {
        return Err(unverified("the active module has no recorded provenance"));
    }
    let provenance: ModuleProvenance =
        serde_json::from_value(frame["active_module_provenance"].clone())
            .map_err(|_| unverified("the module provenance is malformed"))?;
    let ModuleProvenance::Bundle(bundle) = provenance else {
        return Err(unverified(
            "the active module is not a signed program bundle",
        ));
    };
    let trust = bundle
        .publisher_trust
        .as_ref()
        .ok_or_else(|| unverified("the host recorded no publisher trust decision"))?;
    if trust.basis != TrustBasis::SignatureVerified {
        return Err(unverified(
            "the publisher is not accepted by the host trust list",
        ));
    }
    let (Some(manifest), Some(release_proof_signature)) = (
        bundle.release_manifest.as_ref(),
        bundle.release_proof_signature.as_ref(),
    ) else {
        return Err(unverified("the signed release declaration is missing"));
    };
    let record = BundleRecord {
        manifest: manifest.clone(),
        bundle_signature: bundle.bundle_signature.clone(),
        release_proof_signature: Some(release_proof_signature.clone()),
    };
    let verified = record.verify().map_err(|error| {
        ReleaseError::Unverified(format!("the release does not verify: {error}"))
    })?;
    let Some(declaration) = verified.capability_release.as_ref() else {
        return Err(unverified("the capability release declaration is missing"));
    };
    if verified.content_hash != module_hash
        || bundle.program.content_hash != module_hash
        || declaration.release_identity != module_hash
    {
        return Err(unverified(
            "the signed release names a different module than the host runs",
        ));
    }
    if bundle.program.author != verified.author
        || trust.publisher.as_deref() != Some(verified.author.as_str())
    {
        return Err(unverified(
            "the publisher does not match the signed release",
        ));
    }
    Ok(Some(VerifiedRelease {
        identity: ModuleIdentity {
            module_hash: module_hash.to_owned(),
            release_identity: Some(release_manifest_identity(manifest)),
        },
        publisher: verified.author,
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::{ReleaseError, verify_module_info};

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
    }
}
