//! `id world lock` and `id world tag` (#21488): admission locks and the
//! account tags they test, over the world's admin frames.
//!
//! Petnames are resolved here, at save (design §3.3): a `{ petname =
//! "alice" }` atom in a lock document, and a petname given as a subject,
//! are looked up in the author's own petname book and replaced by the
//! account's key before anything reaches the host. The host only ever
//! stores and evaluates keys, so renaming a petname later never changes
//! who a lock admits, and no petname leaves this machine.

use std::path::Path;

use anyhow::{Context, Result, bail};
use id_core::petname::{Petnames, fold, normalize_name};

use super::connect;
use crate::cli::{WorldLockArgs, WorldTagArgs};

/// One owner's petname book, read from a local journal.
struct PetnameBook {
    petnames: Petnames,
    owner: String,
}

impl PetnameBook {
    /// Open `--petnames` for `--owner`, when both were given.
    fn open(file: Option<&Path>, owner: Option<&str>) -> Result<Option<Self>> {
        let (Some(file), Some(owner)) = (file, owner) else {
            return Ok(None);
        };
        if !is_key_hex(owner) {
            bail!("--owner must be 64 hex characters");
        }
        let petnames = Petnames::open(file)
            .with_context(|| format!("opening the petnames journal {}", file.display()))?;
        Ok(Some(Self {
            petnames,
            owner: owner.to_owned(),
        }))
    }

    /// The account key the owner calls `name`. Petnames are compared
    /// case-folded, as the book keeps them unique that way.
    fn key_named(&self, name: &str) -> Result<String> {
        let wanted = fold(
            &normalize_name(name).with_context(|| format!("{name:?} is not a valid petname"))?,
        );
        let mut hits = self
            .petnames
            .of_owner(&self.owner)
            .filter(|(_, petname)| fold(petname) == wanted)
            .map(|(account, _)| account);
        match (hits.next(), hits.next()) {
            (Some(account), None) if is_key_hex(account) => Ok(account.to_ascii_lowercase()),
            (Some(account), None) => {
                bail!("petname {name:?} names {account:?}, which is not an account key")
            }
            (None, _) => bail!("no petname {name:?} in the petname book"),
            (Some(_), Some(_)) => bail!("petname {name:?} names more than one account"),
        }
    }
}

fn is_key_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A subject as given: an account key passes through, anything else is
/// read as a petname when a book was given.
fn resolve_subject(book: Option<&PetnameBook>, subject: &str) -> Result<String> {
    match book {
        Some(book) if !is_key_hex(subject) => book.key_named(subject),
        _ => Ok(subject.to_owned()),
    }
}

/// Replace every `{ petname = "…" }` table in a lock document with the
/// `{ key = "…" }` it names. A document with no petname atoms is
/// returned unchanged and needs no book.
fn resolve_document_petnames(text: &str, book: Option<&PetnameBook>) -> Result<String> {
    if !text.contains("petname") {
        return Ok(text.to_owned());
    }
    let mut doc: toml::Table =
        toml::from_str(text).map_err(|error| anyhow::anyhow!("invalid lock document: {error}"))?;
    let mut found = false;
    for (_, value) in doc.iter_mut() {
        replace_petnames(value, book, &mut found)?;
    }
    if !found {
        return Ok(text.to_owned());
    }
    toml::to_string(&doc).context("writing the resolved lock document")
}

fn replace_petnames(
    value: &mut toml::Value,
    book: Option<&PetnameBook>,
    found: &mut bool,
) -> Result<()> {
    match value {
        toml::Value::Table(table) => {
            if table.len() == 1
                && let Some(toml::Value::String(name)) = table.get("petname")
            {
                *found = true;
                let Some(book) = book else {
                    bail!("the lock document uses petnames; pass --petnames and --owner");
                };
                let key = book.key_named(name)?;
                let mut atom = toml::Table::new();
                atom.insert("key".to_owned(), toml::Value::String(key));
                *table = atom;
                return Ok(());
            }
            for (_, child) in table.iter_mut() {
                replace_petnames(child, book, found)?;
            }
        }
        toml::Value::Array(items) => {
            for child in items {
                replace_petnames(child, book, found)?;
            }
        }
        _ => {}
    }
    Ok(())
}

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
        petnames,
        owner,
        admin_token,
        world,
        addrs,
        no_relay,
    } = args;
    let book = PetnameBook::open(petnames.as_deref(), owner.as_deref())?;
    let subject = subject
        .map(|subject| resolve_subject(book.as_ref(), &subject))
        .transpose()?;
    let locks = match (&*action, &file) {
        ("set", Some(path)) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            let text = resolve_document_petnames(&text, book.as_ref())?;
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
        petnames,
        owner,
        admin_token,
        world,
        addrs,
        no_relay,
    } = args;
    let book = PetnameBook::open(petnames.as_deref(), owner.as_deref())?;
    let subject = resolve_subject(book.as_ref(), &subject)?;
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

    const OWNER: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const ALICE: &str = "3333333333333333333333333333333333333333333333333333333333333333";
    const BOB: &str = "4444444444444444444444444444444444444444444444444444444444444444";

    fn book(dir: &tempfile::TempDir) -> PetnameBook {
        let path = dir.path().join("petnames.jsonl");
        {
            let mut petnames = Petnames::open(&path).unwrap();
            petnames
                .set(OWNER, ALICE, "Alice", std::iter::empty())
                .unwrap();
            petnames.set(OWNER, BOB, "bob", std::iter::empty()).unwrap();
            petnames
                .set(
                    "2222222222222222222222222222222222222222222222222222222222222222",
                    BOB,
                    "carol",
                    std::iter::empty(),
                )
                .unwrap();
        }
        PetnameBook::open(Some(&path), Some(OWNER))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn petname_atoms_become_keys_before_the_document_is_parsed() {
        let dir = tempfile::TempDir::new().unwrap();
        let book = book(&dir);
        let text = resolve_document_petnames(
            "[lock.speak]\nany-of = [{ petname = \"alice\" }, { role = \"mod\" }]\n\n[lock.enter]\npetname = \"Bob\"\n",
            Some(&book),
        )
        .unwrap();
        let locks = lock_document(&text).unwrap();
        assert_eq!(
            locks,
            vec![
                ("enter", serde_json::json!({ "key": BOB })),
                (
                    "speak",
                    serde_json::json!({ "any-of": [{ "key": ALICE }, { "role": "mod" }] })
                ),
            ]
        );
    }

    #[test]
    fn petnames_are_read_only_from_the_owners_book() {
        let dir = tempfile::TempDir::new().unwrap();
        let book = book(&dir);
        // "carol" is another owner's petname, so this owner has none.
        let error = resolve_document_petnames("[lock.enter]\npetname = \"carol\"\n", Some(&book))
            .unwrap_err();
        assert!(error.to_string().contains("no petname"), "{error}");
    }

    #[test]
    fn a_petname_document_without_a_book_is_refused() {
        let error =
            resolve_document_petnames("[lock.enter]\npetname = \"alice\"\n", None).unwrap_err();
        assert!(error.to_string().contains("--petnames"), "{error}");
    }

    #[test]
    fn a_document_without_petnames_is_left_as_written() {
        let text = "[lock.speak]\nnot = { tag = \"muted\" }\n";
        assert_eq!(resolve_document_petnames(text, None).unwrap(), text);
    }

    #[test]
    fn subjects_resolve_by_petname_and_keys_pass_through() {
        let dir = tempfile::TempDir::new().unwrap();
        let book = book(&dir);
        assert_eq!(resolve_subject(Some(&book), "ALICE").unwrap(), ALICE);
        assert_eq!(resolve_subject(Some(&book), BOB).unwrap(), BOB);
        assert_eq!(resolve_subject(None, "ada").unwrap(), "ada");
        assert!(resolve_subject(Some(&book), "nobody").is_err());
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
