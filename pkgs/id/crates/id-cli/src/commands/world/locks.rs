//! `id world lock` and `id world tag` (#21488): admission locks and the
//! account tags they test, over the world's admin frames.

use anyhow::{Context, Result};

use super::connect;
use crate::cli::{WorldLockArgs, WorldTagArgs};

/// The locks a `[lock.<verb>]` document sets, as `(verb, lock JSON)`
/// pairs in verb order. The document is checked here first, so a bad
/// one fails before anything reaches the host.
fn lock_document(text: &str) -> Result<Vec<(&'static str, serde_json::Value)>> {
    let locks = id_caps::admission_lock::parse_lock_doc(text)
        .map_err(|error| anyhow::anyhow!("invalid lock document: {error}"))?;
    locks
        .into_iter()
        .map(|(verb, lock)| Ok((verb.name(), serde_json::to_value(&lock)?)))
        .collect()
}

/// Run `id world lock`.
pub(super) async fn lock(args: WorldLockArgs) -> Result<()> {
    let WorldLockArgs {
        node,
        action,
        verb,
        file,
        subject,
        scopes,
        admin_token,
        world,
        addrs,
        no_relay,
    } = args;
    let locks = match (&*action, &file) {
        ("set", Some(path)) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            let locks = lock_document(&text)?;
            anyhow::ensure!(!locks.is_empty(), "{} sets no locks", path.display());
            locks
        }
        _ => Vec::new(),
    };
    let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
    let result: Result<()> = async {
        match &*action {
            "set" => {
                // Each admin frame opens and closes its own session, so
                // every lock goes over a fresh connection.
                let mut first = Some(client);
                for (verb, lock) in &locks {
                    let (extra, mut session) = match first.take() {
                        Some(session) => (None, session),
                        None => {
                            let (extra, session) =
                                connect(&node, &addrs, no_relay, world.as_deref()).await?;
                            (Some(extra), session)
                        }
                    };
                    let version = session.set_world_lock(&admin_token, verb, lock).await;
                    session.close();
                    if let Some(extra) = extra {
                        extra.close().await;
                    }
                    println!("{verb}: version {}", version?);
                }
                Ok(())
            }
            "clear" => {
                let verb = verb.as_deref().context("clear needs a verb")?;
                let cleared = client.clear_world_lock(&admin_token, verb).await;
                client.close();
                println!(
                    "{verb}: {}",
                    if cleared? { "cleared" } else { "had no lock" }
                );
                Ok(())
            }
            "test" => {
                let verb = verb.as_deref().context("test needs a verb")?;
                let subject = subject.as_deref().context("test needs --subject")?;
                let scopes = (!scopes.is_empty()).then_some(scopes.as_slice());
                let answer = client
                    .test_world_lock(&admin_token, verb, subject, scopes)
                    .await;
                client.close();
                println!("{}", serde_json::to_string(&answer?)?);
                Ok(())
            }
            _ => {
                let locks = client.world_locks(&admin_token).await;
                client.close();
                let locks = locks?;
                if locks.is_empty() {
                    println!("no locks");
                }
                for lock in locks {
                    println!("{}", serde_json::to_string(&lock)?);
                }
                Ok(())
            }
        }
    }
    .await;
    endpoint.close().await;
    result
}

/// Run `id world tag`.
pub(super) async fn tag(args: WorldTagArgs) -> Result<()> {
    let WorldTagArgs {
        node,
        action,
        subject,
        tag,
        admin_token,
        world,
        addrs,
        no_relay,
    } = args;
    let add = action == "add";
    let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
    let changed = client.set_tag(&admin_token, &subject, &tag, add).await;
    client.close();
    endpoint.close().await;
    let changed = changed?;
    println!(
        "{subject}: {}",
        match (add, changed) {
            (true, true) => "tagged",
            (true, false) => "already tagged",
            (false, true) => "untagged",
            (false, false) => "was not tagged",
        }
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_document_becomes_one_json_lock_per_verb() {
        let locks = lock_document(
            "[lock.speak]\nnot = { tag = \"muted\" }\n\n[lock.enter]\nrole = \"member\"\n",
        )
        .unwrap();
        assert_eq!(
            locks,
            vec![
                ("enter", serde_json::json!({"role": "member"})),
                ("speak", serde_json::json!({"not": {"tag": "muted"}})),
            ]
        );
    }

    #[test]
    fn a_bad_lock_document_fails_before_any_connection() {
        let error = lock_document("[lock.dance]\nrole = \"x\"\n").unwrap_err();
        assert!(
            error.to_string().contains("invalid lock document"),
            "{error}"
        );
    }
}
