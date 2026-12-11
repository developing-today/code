//! The join frame `id world join` and `id world logs` send, bound to the world's verified
//! release (#19253, #20452).
//!
//! A host with an active module admits only joins that name it. Over
//! iroh, the command first asks the host which module it runs (`info`)
//! and checks that module's signed release with
//! [`verify_active_release`], the same check the browser and terminal
//! shells make; the join then names the module hash and the release
//! identity, and the host rechecks both atomically with admission.
//! `--module-hash` skips the check and binds the join to a module the
//! caller trusts some other way. Over SSH the gateway binds the join
//! to its active module itself.

use anyhow::{Context, Result};
use id_worlds::release_preflight::verify_active_release;
use id_worlds::world_net::WorldClient;
use serde_json::{Value, json};

/// The module a join is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct JoinModule {
    pub(super) module_hash: String,
    pub(super) release_identity: Option<String>,
    pub(super) publisher: Option<String>,
}

/// The `join` frame: `capability`, `after`, and the module identity
/// when there is one.
pub(super) fn join_frame(
    capability: &str,
    after: Option<u64>,
    module: Option<&JoinModule>,
) -> Value {
    let mut join = json!({
        "type": "join",
        "capability": capability,
        "after": after,
    });
    if let Some(module) = module {
        join["expected_module_hash"] = json!(module.module_hash);
        if let Some(release_identity) = &module.release_identity {
            join["expected_release_identity"] = json!(release_identity);
        }
    }
    join
}

/// The module given on the command line, if any.
pub(super) fn given_module(
    module_hash: Option<String>,
    release_identity: Option<String>,
) -> Option<JoinModule> {
    module_hash.map(|module_hash| JoinModule {
        module_hash,
        release_identity,
        publisher: None,
    })
}

/// The module a join on `client` is bound to: the one `given` on the
/// command line, or else the world's verified release.
///
/// # Errors
///
/// As [`verified_module`], when no module is given.
pub(super) async fn bound_module(
    client: &mut WorldClient,
    capability: &str,
    given: Option<JoinModule>,
) -> Result<Option<JoinModule>> {
    match given {
        Some(module) => Ok(Some(module)),
        None => verified_module(client, capability).await,
    }
}

/// Ask the host which module the world runs and verify its signed
/// release: `None` for a world with no active module.
///
/// # Errors
///
/// The query fails, or the active module has no verifiable signed
/// release; the message names `--module-hash` as the way to trust one.
pub(super) async fn verified_module(
    client: &mut WorldClient,
    capability: &str,
) -> Result<Option<JoinModule>> {
    let info = client
        .info_details(capability)
        .await
        .context("ask the host which module the world runs")?;
    let Some(module_hash) = info.active_module_hash else {
        return Ok(None);
    };
    let release = verify_active_release(&module_hash, info.active_module_provenance.as_ref())
        .with_context(|| {
            format!(
                "cannot verify the world's module {module_hash}; pass --module-hash to join a module you trust"
            )
        })?;
    Ok(Some(JoinModule {
        module_hash: release.module_hash,
        release_identity: Some(release.release_identity),
        publisher: Some(release.publisher),
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::{JoinModule, given_module, join_frame};

    #[test]
    fn an_unbound_join_names_no_module() {
        assert_eq!(
            join_frame("cap", Some(3), None),
            json!({"type": "join", "capability": "cap", "after": 3})
        );
    }

    #[test]
    fn a_bound_join_names_the_module_and_its_release() {
        let module = JoinModule {
            module_hash: "m1".to_owned(),
            release_identity: Some("r1".to_owned()),
            publisher: Some("p1".to_owned()),
        };
        let join = join_frame("cap", None, Some(&module));
        assert_eq!(join["expected_module_hash"], json!("m1"));
        assert_eq!(join["expected_release_identity"], json!("r1"));
        assert!(join["after"].is_null());

        let bare = given_module(Some("m2".to_owned()), None).unwrap();
        let join = join_frame("cap", None, Some(&bare));
        assert_eq!(join["expected_module_hash"], json!("m2"));
        assert!(join.get("expected_release_identity").is_none());
        assert_eq!(given_module(None, Some("r".to_owned())), None);
    }
}
