//! Petnames: private names one signed-in account gives another account.
//!
//! A petname lives in its owner's `petnames.jsonl` and nowhere else. It is
//! never replicated, never sent in an envelope and never written to the
//! directory journal. Account names are alleged, so the store refuses a
//! petname that could be taken for someone else's name.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::Refusal;
pub use crate::is_format_char;

const MAX_PETNAME_CHARS: usize = 64;
const FINGERPRINT_CHARS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Record {
    Set {
        owner: String,
        account: String,
        name: String,
    },
    Remove {
        owner: String,
        account: String,
    },
}

/// Each owner's petnames, keyed by `(owner, account)`.
#[derive(Debug, Default)]
pub struct Petnames {
    names: BTreeMap<(String, String), String>,
    journal: Option<PathBuf>,
}

impl Petnames {
    /// An empty store that writes nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open the store at `path`, replaying every line already there.
    ///
    /// Replayed names are validated against the normalization, fold-uniqueness,
    /// and skeleton-uniqueness invariants enforced by [`Self::set`]. The alleged
    /// name check is intentionally exempt at load time: this API has no directory
    /// state, so only conflicts among this owner's stored petnames can be checked.
    ///
    /// A torn final line — a record left by a crash mid-append, parseable
    /// or not, without its terminating newline — is dropped and truncated away,
    /// mirroring `Outbox::open` and the world journal; any other
    /// malformed line still fails the open.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, a complete line is malformed, or a
    /// complete `Set` record violates a petname invariant.
    pub fn open(path: &Path) -> Result<Self> {
        let mut store = Self {
            names: BTreeMap::new(),
            journal: Some(path.to_path_buf()),
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(store),
            Err(error) => return Err(error.into()),
        };
        let mut kept = 0;
        for (number, line) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
            if !line.ends_with(b"\n") {
                break;
            }
            let text = std::str::from_utf8(line)
                .with_context(|| format!("petname journal line {} is malformed", number + 1))?;
            if text.trim().is_empty() {
                kept += line.len();
                continue;
            }
            match serde_json::from_str::<Record>(text.trim_end()) {
                Ok(record) => {
                    store.apply(record, Some(number + 1)).with_context(|| {
                        format!("petname journal line {} is invalid", number + 1)
                    })?;
                    kept += line.len();
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("petname journal line {} is malformed", number + 1)
                    });
                }
            }
        }
        if kept < bytes.len() {
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)?
                .set_len(kept as u64)?;
        }
        Ok(store)
    }

    /// The petname `owner` gave `account`, if any.
    #[must_use]
    pub fn get(&self, owner: &str, account: &str) -> Option<&str> {
        self.names
            .get(&(owner.to_owned(), account.to_owned()))
            .map(String::as_str)
    }

    /// Every petname `owner` has given, as `(account, name)`.
    pub fn of_owner<'a>(&'a self, owner: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.names
            .iter()
            .filter(move |((o, _), _)| o == owner)
            .map(|((_, account), name)| (account.as_str(), name.as_str()))
    }

    /// Give `account` the petname `name`, replacing any petname it had.
    ///
    /// `alleged` is every account's name as the directory states it, so a
    /// name that looks like a contact's is refused.
    ///
    /// # Errors
    ///
    /// Fails with a [`Refusal::Conflict`] if another contact already has the
    /// name, or if it is confusable with another contact's name. Fails with a
    /// plain error if the name is empty, too long, or has control or format characters.
    pub fn set<'a>(
        &mut self,
        owner: &str,
        account: &str,
        name: &str,
        alleged: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<()> {
        let name = normalize_name(name)?;
        let folded = fold(&name);
        let shape = skeleton(&name);
        for (other, petname) in self.of_owner(owner) {
            if other == account {
                continue;
            }
            if fold(petname) == folded {
                return Err(Refusal::Conflict(format!(
                    "{petname} is already a petname for another contact"
                ))
                .into());
            }
            if skeleton(petname) == shape {
                return Err(looks_like(petname));
            }
        }
        for (id, alleged_name) in alleged {
            if id == account {
                continue;
            }
            if fold(alleged_name) == folded || skeleton(alleged_name) == shape {
                return Err(looks_like(alleged_name));
            }
        }
        self.commit(Record::Set {
            owner: owner.to_owned(),
            account: account.to_owned(),
            name,
        })
    }

    /// Change the petname `account` already has.
    ///
    /// # Errors
    ///
    /// Fails with a [`Refusal::NotFound`] if `account` has no petname, and as
    /// [`Self::set`] does for the new name.
    pub fn rename<'a>(
        &mut self,
        owner: &str,
        account: &str,
        name: &str,
        alleged: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<()> {
        ensure_has(self, owner, account)?;
        self.set(owner, account, name, alleged)
    }

    /// Forget the petname `owner` gave `account`.
    ///
    /// # Errors
    ///
    /// Fails with a [`Refusal::NotFound`] if there is no such petname.
    pub fn remove(&mut self, owner: &str, account: &str) -> Result<()> {
        ensure_has(self, owner, account)?;
        self.commit(Record::Remove {
            owner: owner.to_owned(),
            account: account.to_owned(),
        })
    }

    fn apply(&mut self, record: Record, line: Option<usize>) -> Result<()> {
        match record {
            Record::Set {
                owner,
                account,
                name,
            } => {
                let normalized = normalize_name(&name).with_context(|| {
                    line.map_or_else(
                        || "invalid petname".to_owned(),
                        |number| {
                            format!("petname journal line {number} violates name normalization")
                        },
                    )
                })?;
                ensure!(
                    normalized == name,
                    "{}petname is not stored in normalized form",
                    line.map_or_else(String::new, |number| {
                        format!("petname journal line {number} violates name normalization: ")
                    })
                );
                for ((other_owner, other_account), other_name) in &self.names {
                    if other_owner != &owner || other_account == &account {
                        continue;
                    }
                    ensure!(
                        fold(other_name) != fold(&normalized),
                        "{}petname duplicates another contact by folded spelling",
                        line.map_or_else(String::new, |number| {
                            format!("petname journal line {number} violates fold uniqueness: ")
                        })
                    );
                    ensure!(
                        skeleton(other_name) != skeleton(&normalized),
                        "{}petname is confusable with another contact's petname",
                        line.map_or_else(String::new, |number| {
                            format!("petname journal line {number} violates skeleton uniqueness: ")
                        })
                    );
                }
                self.names.insert((owner, account), normalized);
            }
            Record::Remove { owner, account } => {
                self.names.remove(&(owner, account));
            }
        }
        Ok(())
    }

    fn commit(&mut self, record: Record) -> Result<()> {
        self.commit_with_parent_sync(record, |dir| {
            std::fs::File::open(dir)?.sync_all()
        })
    }

    /// [`Self::commit`] with the parent-directory sync step supplied by
    /// the caller, so a test can inject the post-create sync failure that
    /// must be reported instead of acknowledged as durable.
    fn commit_with_parent_sync(
        &mut self,
        record: Record,
        sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<()> {
        if let Some(path) = &self.journal {
            append_with_parent_sync(path, &record, sync_parent)?;
        }
        self.apply(record, None)?;
        Ok(())
    }
}

/// Appends one record as a line, and syncs it to disk. Appends to an
/// existing journal are durable once the file data is synced, but a
/// freshly created journal is a new directory entry: without a parent
/// sync after creation, a crash can lose the whole journal even though
/// the append reported success — and [`Petnames::open`] treats the
/// missing file as an empty store, so the record would disappear. The
/// creation path therefore syncs the parent and propagates a failure,
/// which also keeps the in-memory store unchanged (callers apply only
/// after this returns).
fn append_with_parent_sync(
    path: &Path,
    record: &Record,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let mut line = serde_json::to_vec(record)?;
    line.push(b'\n');
    let created = !path.exists();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(&line)?;
    file.sync_data()?;
    if created {
        let dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        sync_parent(dir).with_context(|| {
            format!(
                "sync {} (after create; the new file at {} is not durable)",
                dir.display(),
                path.display()
            )
        })?;
    }
    Ok(())
}

fn ensure_has(petnames: &Petnames, owner: &str, account: &str) -> Result<()> {
    if petnames.get(owner, account).is_none() {
        return Err(Refusal::NotFound(format!("no petname for {account}")).into());
    }
    Ok(())
}

fn looks_like(name: &str) -> anyhow::Error {
    Refusal::Conflict(format!("that name looks too much like {name}")).into()
}

/// The name with every format character (category Cf) removed, for the
/// comparison path: a petname stored before Cf was refused, or an
/// alleged name carrying Cf, must compare by what it renders as.
fn strip_format_chars(name: &str) -> String {
    name.chars().filter(|&c| !is_format_char(c)).collect()
}

/// The name, trimmed, if it is usable as a petname.
///
/// # Errors
///
/// Fails if the name is empty, longer than 64 characters, or has control
/// or format characters.
pub fn normalize_name(name: &str) -> Result<String> {
    let name = name.trim();
    ensure!(!name.is_empty(), "a petname cannot be empty");
    ensure!(
        name.chars().count() <= MAX_PETNAME_CHARS,
        "a petname is at most {MAX_PETNAME_CHARS} characters"
    );
    ensure!(
        !name.chars().any(char::is_control),
        "a petname cannot contain control characters"
    );
    ensure!(
        !name.chars().any(is_format_char),
        "a petname cannot contain format characters"
    );
    Ok(name.to_owned())
}

/// The name in lower case, for comparing two names as the same spelling.
///
/// Format characters are stripped first, so a name stored with one
/// (before they were refused) cannot spoof by the comparison path.
#[must_use]
pub fn fold(name: &str) -> String {
    strip_format_chars(name).to_lowercase()
}

/// The name's UTS #39 confusable skeleton, plus the petname-specific ASCII
/// look-alike rules, so cross-script look-alikes and `PayPa1`/`PayPal` compare
/// equal. The fold lowercases first, so capital `I` lands in the `i` class and
/// maps to `l` with `1` and `|` (#2069); `8` maps to `b`, symmetric with the
/// other mapped digits.
#[must_use]
pub fn skeleton(name: &str) -> String {
    let folded = fold(name);
    let unicode_skeleton: String = unicode_security::skeleton(&folded).collect();
    let folded_skeleton = fold(&unicode_skeleton);
    let mapped: String = folded_skeleton
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | '|' | 'i' => 'l',
            '3' => 'e',
            '5' | '$' => 's',
            '8' => 'b',
            '@' => 'a',
            other => other,
        })
        .collect();
    mapped.replace("rn", "m").replace("vv", "w")
}

/// One account as the viewer sees it, for labelling.
#[derive(Debug, Clone, Copy)]
pub struct Contact<'a> {
    /// The account ID, which is its public key in hex.
    pub id: &'a str,
    /// The name the account states for itself.
    pub alleged: &'a str,
    /// The viewer's petname for it, if any.
    pub petname: Option<&'a str>,
}

/// How a contact is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// The viewer's own name for the contact.
    Petname(String),
    /// A petname that another contact shares, with a fingerprint to tell them apart.
    SharedPetname {
        /// The petname.
        name: String,
        /// The first hex characters of the account ID.
        fingerprint: String,
    },
    /// The contact's own, unverified name, with a fingerprint.
    Alleged {
        /// The name the contact states.
        name: String,
        /// The first hex characters of the account ID.
        fingerprint: String,
    },
}

impl Label {
    /// The label as plain text.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Petname(name) => name.clone(),
            Self::SharedPetname { name, fingerprint } => format!("{name} {fingerprint}"),
            Self::Alleged { name, fingerprint } => {
                format!("{name} (unverified {fingerprint})")
            }
        }
    }
}

/// The first hex characters of an account ID, enough to tell two contacts apart.
#[must_use]
pub fn fingerprint(id: &str) -> String {
    id.chars().take(FINGERPRINT_CHARS).collect()
}

/// How each contact is shown: its petname if it has one, otherwise its
/// alleged name marked unverified. Petnames that collide by skeleton
/// (look-alike) comparison get a fingerprint on both contacts, so a legacy
/// stored name that `set` would now refuse still renders distinctly (#2069).
#[must_use]
pub fn labels(contacts: &[Contact<'_>]) -> Vec<Label> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for petname in contacts.iter().filter_map(|contact| contact.petname) {
        *counts.entry(skeleton(petname)).or_default() += 1;
    }
    contacts
        .iter()
        .map(|contact| match contact.petname {
            Some(petname) if counts.get(&skeleton(petname)).copied().unwrap_or(0) > 1 => {
                Label::SharedPetname {
                    name: petname.to_owned(),
                    fingerprint: fingerprint(contact.id),
                }
            }
            Some(petname) => Label::Petname(petname.to_owned()),
            None => Label::Alleged {
                name: contact.alleged.to_owned(),
                fingerprint: fingerprint(contact.id),
            },
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const ALICE: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
    const BOB: &str = "bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22";
    const CAROL: &str = "cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33cc33";
    const OWNER: &str = "00000000000000000000000000000000000000000000000000000000000000ff";

    fn names() -> Vec<(&'static str, &'static str)> {
        vec![(ALICE, "Alice"), (BOB, "Bob"), (CAROL, "Carol")]
    }

    fn refusal(error: &anyhow::Error) -> Option<&Refusal> {
        error.downcast_ref::<Refusal>()
    }

    #[test]
    fn a_name_is_refused_for_a_second_contact_either_way() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Bo", names()).unwrap();
        let taken = store.set(OWNER, BOB, "Bo", names()).unwrap_err();
        assert!(matches!(refusal(&taken), Some(Refusal::Conflict(_))));
        let folded = store.set(OWNER, BOB, "bo", names()).unwrap_err();
        assert!(matches!(refusal(&folded), Some(Refusal::Conflict(_))));
        store.set(OWNER, BOB, "Bobby", names()).unwrap();
        let renamed_onto = store.rename(OWNER, BOB, "BO", names()).unwrap_err();
        assert!(matches!(refusal(&renamed_onto), Some(Refusal::Conflict(_))));
        assert_eq!(store.get(OWNER, BOB), Some("Bobby"));
    }

    #[test]
    fn a_confusable_name_is_refused() {
        let mut store = Petnames::new();
        let alleged = [(ALICE, "PayPal"), (BOB, "Bob")];
        let error = store.set(OWNER, CAROL, "PayPa1", alleged).unwrap_err();
        assert!(matches!(refusal(&error), Some(Refusal::Conflict(_))));
        assert!(store.get(OWNER, CAROL).is_none());
    }

    #[test]
    fn test_cross_script_confusables_are_refused_for_petnames_and_alleged_names() {
        for (latin, confusable) in [
            ("Alice", "Аlice"),
            ("PayPal", "Pаypal"),
            ("Bob", "Bоb"),
            ("Peter", "Pеter"),
            ("Carol", "Сarol"),
            ("bob", "bοb"),
        ] {
            let mut store = Petnames::new();
            store.set(OWNER, ALICE, latin, []).unwrap();
            let error = store.set(OWNER, BOB, confusable, []).unwrap_err();
            assert!(
                matches!(refusal(&error), Some(Refusal::Conflict(_))),
                "{confusable:?} should not mimic the existing petname {latin:?}"
            );

            let mut store = Petnames::new();
            let error = store
                .set(OWNER, BOB, confusable, [(ALICE, latin)])
                .unwrap_err();
            assert!(
                matches!(refusal(&error), Some(Refusal::Conflict(_))),
                "{confusable:?} should not mimic the alleged name {latin:?}"
            );
        }
    }

    #[test]
    fn test_ascii_confusable_controls_remain_refused() {
        for (latin, confusable) in [("PayPal", "PayPa1"), ("mum", "rnurn"), ("Mom", "M0m")] {
            let mut store = Petnames::new();
            store.set(OWNER, ALICE, latin, []).unwrap();
            let error = store.set(OWNER, BOB, confusable, []).unwrap_err();
            assert!(
                matches!(refusal(&error), Some(Refusal::Conflict(_))),
                "{confusable:?} should remain confusable with {latin:?}"
            );
        }
    }

    #[test]
    fn test_unrelated_and_single_script_cyrillic_petnames_are_accepted() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Иван", []).unwrap();
        store.set(OWNER, BOB, "Dana", []).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Иван"));
        assert_eq!(store.get(OWNER, BOB), Some("Dana"));
    }

    #[test]
    fn test_legacy_cross_script_petname_collisions_get_fingerprints() {
        let contacts = [
            Contact {
                id: ALICE,
                alleged: "Alice",
                petname: Some("PayPal"),
            },
            Contact {
                id: BOB,
                alleged: "Bob",
                petname: Some("Pаypal"),
            },
        ];
        assert_eq!(
            labels(&contacts),
            vec![
                Label::SharedPetname {
                    name: "PayPal".to_owned(),
                    fingerprint: "aa11aa".to_owned(),
                },
                Label::SharedPetname {
                    name: "Pаypal".to_owned(),
                    fingerprint: "bb22bb".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn test_a_capital_i_confusable_name_is_refused() {
        // #2069: PayPaI must be refused exactly like PayPa1.
        let mut store = Petnames::new();
        let alleged = [(ALICE, "PayPal"), (BOB, "Bob")];
        let error = store.set(OWNER, CAROL, "PayPaI", alleged).unwrap_err();
        assert!(matches!(refusal(&error), Some(Refusal::Conflict(_))));
        assert!(store.get(OWNER, CAROL).is_none());
    }

    #[test]
    fn test_an_eight_confusable_name_is_refused() {
        // #2069: 8ob must be refused exactly like B0b.
        let mut store = Petnames::new();
        let alleged = [(ALICE, "PayPal"), (BOB, "Bob")];
        let error = store.set(OWNER, CAROL, "8ob", alleged).unwrap_err();
        assert!(matches!(refusal(&error), Some(Refusal::Conflict(_))));
        assert!(store.get(OWNER, CAROL).is_none());
    }

    #[test]
    fn a_confusable_name_already_given_to_a_contact_is_refused() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Mom", names()).unwrap();
        let error = store.set(OWNER, BOB, "M0m", names()).unwrap_err();
        assert!(matches!(refusal(&error), Some(Refusal::Conflict(_))));
    }

    #[test]
    fn an_unrelated_name_is_accepted() {
        let mut store = Petnames::new();
        store.set(OWNER, CAROL, "Dana", names()).unwrap();
        assert_eq!(store.get(OWNER, CAROL), Some("Dana"));
    }

    #[test]
    fn an_account_may_keep_its_own_alleged_name_as_a_petname() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Alice", names()).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Alice"));
    }

    #[test]
    fn rename_changes_the_name_and_needs_an_existing_one() {
        let mut store = Petnames::new();
        let missing = store.rename(OWNER, ALICE, "Ali", names()).unwrap_err();
        assert!(matches!(refusal(&missing), Some(Refusal::NotFound(_))));
        store.set(OWNER, ALICE, "Ali", names()).unwrap();
        store.rename(OWNER, ALICE, "Alix", names()).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Alix"));
    }

    #[test]
    fn remove_forgets_the_name_and_frees_it() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Ali", names()).unwrap();
        store.remove(OWNER, ALICE).unwrap();
        assert!(store.get(OWNER, ALICE).is_none());
        let missing = store.remove(OWNER, ALICE).unwrap_err();
        assert!(matches!(refusal(&missing), Some(Refusal::NotFound(_))));
        store.set(OWNER, BOB, "Ali", names()).unwrap();
    }

    #[test]
    fn petnames_are_private_to_their_owner() {
        let mut store = Petnames::new();
        store.set(OWNER, ALICE, "Ali", names()).unwrap();
        assert!(store.get(BOB, ALICE).is_none());
        store.set(BOB, CAROL, "Ali", names()).unwrap();
    }

    #[test]
    fn restart_reloads_every_change() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        {
            let mut store = Petnames::open(&path).unwrap();
            store.set(OWNER, ALICE, "Ali", names()).unwrap();
            store.set(OWNER, BOB, "Bobby", names()).unwrap();
            store.rename(OWNER, BOB, "Robert", names()).unwrap();
            store.remove(OWNER, ALICE).unwrap();
        }
        let store = Petnames::open(&path).unwrap();
        assert!(store.get(OWNER, ALICE).is_none());
        assert_eq!(store.get(OWNER, BOB), Some("Robert"));
    }

    // Oracle (#16715): creating petnames.jsonl is a new directory entry
    // and needs a parent-directory sync after the file sync; appending
    // to an existing journal does not (the file-data sync covers it).
    #[test]
    fn commit_syncs_the_parent_only_when_it_creates_the_journal() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let mut store = Petnames::open(&path).unwrap();

        let syncs = std::cell::Cell::new(0_u32);
        store
            .commit_with_parent_sync(
                Record::Set {
                    owner: OWNER.to_owned(),
                    account: ALICE.to_owned(),
                    name: "Ali".to_owned(),
                },
                |synced_dir| {
                    assert_eq!(synced_dir, dir.path());
                    assert!(path.exists(), "sync ran before the file was created");
                    syncs.set(syncs.get() + 1);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        store
            .commit_with_parent_sync(
                Record::Set {
                    owner: OWNER.to_owned(),
                    account: BOB.to_owned(),
                    name: "Bobby".to_owned(),
                },
                |_| {
                    syncs.set(syncs.get() + 1);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            syncs.get(),
            1,
            "append to an existing journal must not re-sync"
        );

        let store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Ali"));
        assert_eq!(store.get(OWNER, BOB), Some("Bobby"));
    }

    // Oracle (#16715): a parent-directory sync failure on first creation
    // is returned to the caller as an error, not acknowledged as a
    // durable record — and the in-memory store stays unchanged.
    #[test]
    fn a_parent_sync_failure_on_creation_is_not_acknowledged() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let mut store = Petnames::open(&path).unwrap();
        let error = store
            .commit_with_parent_sync(
                Record::Set {
                    owner: OWNER.to_owned(),
                    account: ALICE.to_owned(),
                    name: "Ali".to_owned(),
                },
                |_| Err(std::io::Error::other("injected directory sync failure")),
            )
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("injected directory sync failure"),
            "the caller must see the sync failure: {error:#}"
        );
        assert!(store.get(OWNER, ALICE).is_none());
    }

    #[test]
    fn a_malformed_line_fails_the_open() {
        // A malformed line that is newline-terminated (here: mid-file,
        // with a valid record after it) is corruption, not a torn tail.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let mut store = Petnames::open(&path).unwrap();
        store.set(OWNER, ALICE, "Ali", names()).unwrap();
        drop(store);
        let good = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{good}not json\n{good}")).unwrap();
        assert!(Petnames::open(&path).is_err());
    }

    fn assert_invalid_journal_name(name: &str, expected: &str) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let records = [
            Record::Set {
                owner: OWNER.to_owned(),
                account: ALICE.to_owned(),
                name: "PayPal".to_owned(),
            },
            Record::Set {
                owner: OWNER.to_owned(),
                account: BOB.to_owned(),
                name: name.to_owned(),
            },
        ];
        let journal = records
            .iter()
            .map(|record| serde_json::to_string(record).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        std::fs::write(&path, journal).unwrap();

        let error = Petnames::open(&path)
            .err()
            .expect("invalid journal should fail");
        let message = format!("{error:#}");
        assert!(message.contains("line 2"), "{message}");
        assert!(message.contains(expected), "{message}");
    }

    #[test]
    fn journal_rejects_fold_duplicate_petnames() {
        assert_invalid_journal_name("paypal", "fold uniqueness");
    }

    #[test]
    fn journal_rejects_format_characters_in_petnames() {
        assert_invalid_journal_name("Pay\u{200b}Pal", "name normalization");
    }

    #[test]
    fn journal_rejects_overlong_petnames() {
        assert_invalid_journal_name(&"x".repeat(65), "name normalization");
    }

    #[test]
    fn journal_rejects_skeleton_duplicate_petnames() {
        assert_invalid_journal_name("PayPa1", "skeleton uniqueness");
    }

    #[test]
    fn a_journal_written_by_set_reopens_unchanged() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        {
            let mut store = Petnames::open(&path).unwrap();
            store.set(OWNER, ALICE, "PayPal", []).unwrap();
            store.set(OWNER, BOB, "Dana", []).unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();
        let store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("PayPal"));
        assert_eq!(store.get(OWNER, BOB), Some("Dana"));
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    mod replay_property {
        use super::*;
        use proptest::prelude::*;

        const OWNERS: [&str; 2] = ["owner-a", "owner-b"];
        const ACCOUNTS: [&str; 3] = [ALICE, BOB, CAROL];
        const NAMES: [&str; 8] = [
            "PayPal", "Dana", "Mom", "Rex", "Sunny", "Kite", "Bobby", "Zed",
        ];

        fn op_strategy() -> impl Strategy<Value = (usize, usize, usize, bool)> {
            (
                0..OWNERS.len(),
                0..ACCOUNTS.len(),
                0..NAMES.len(),
                any::<bool>(),
            )
        }

        proptest! {
            /// Oracle: the replayed state equals the model built from exactly
            /// the mutations the write path accepted — a journal written by
            /// set()/remove() always reopens, and reopens to the same state.
            #[test]
            fn generated_write_sequences_reopen_to_the_model_state(
                ops in prop::collection::vec(op_strategy(), 0..40),
            ) {
                let dir = TempDir::new().unwrap();
                let path = dir.path().join("petnames.jsonl");
                let mut model: BTreeMap<(String, String), String> = BTreeMap::new();
                {
                    let mut store = Petnames::open(&path).unwrap();
                    for (owner, account, name, remove) in &ops {
                        let (owner, account, name) =
                            (OWNERS[*owner], ACCOUNTS[*account], NAMES[*name]);
                        if *remove {
                            if store.remove(owner, account).is_ok() {
                                model.remove(&(owner.to_owned(), account.to_owned()));
                            }
                        } else if store.set(owner, account, name, []).is_ok() {
                            model.insert((owner.to_owned(), account.to_owned()), name.to_owned());
                        }
                    }
                }
                let bytes_before = std::fs::read(&path).unwrap_or_default();
                let reopened = Petnames::open(&path).unwrap();
                for owner in OWNERS {
                    let replayed: BTreeMap<String, String> = reopened
                        .of_owner(owner)
                        .map(|(account, name)| (account.to_owned(), name.to_owned()))
                        .collect();
                    let expected: BTreeMap<String, String> = model
                        .iter()
                        .filter(|((o, _), _)| o == owner)
                        .map(|((_, account), name)| (account.clone(), name.clone()))
                        .collect();
                    prop_assert_eq!(replayed, expected);
                }
                prop_assert_eq!(std::fs::read(&path).unwrap_or_default(), bytes_before);
            }

            /// Oracle: a journal whose second record is a generated mutation
            /// of the first record's name that set() refuses — a fold
            /// duplicate, a format-carrying spelling, or an overlong name —
            /// is rejected at load, naming line 2.
            #[test]
            fn generated_refused_records_fail_load_at_line_2(
                base in prop::sample::select(NAMES.to_vec()),
                mutation in 0..3u8,
            ) {
                let mutated = match mutation {
                    0 => base.to_lowercase(),
                    1 => {
                        let mut name = base.to_owned();
                        name.insert(2, '\u{200b}');
                        name
                    }
                    _ => base.repeat(30),
                };
                prop_assert_ne!(&mutated, base);
                let records = [
                    Record::Set {
                        owner: OWNER.to_owned(),
                        account: ALICE.to_owned(),
                        name: base.to_owned(),
                    },
                    Record::Set {
                        owner: OWNER.to_owned(),
                        account: BOB.to_owned(),
                        name: mutated,
                    },
                ];
                let journal = records
                    .iter()
                    .map(|record| serde_json::to_string(record).unwrap())
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                let dir = TempDir::new().unwrap();
                let path = dir.path().join("petnames.jsonl");
                std::fs::write(&path, journal).unwrap();
                let error = Petnames::open(&path)
                    .err()
                    .expect("refused-at-write record must fail load");
                let message = format!("{error:#}");
                prop_assert!(message.contains("line 2"), "{}", message);
            }
        }
    }

    #[test]
    fn a_torn_final_line_is_dropped_and_truncated() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let mut store = Petnames::open(&path).unwrap();
        store.set(OWNER, ALICE, "José", names()).unwrap();
        drop(store);
        let good = std::fs::read(&path).unwrap();
        // A crash after the first byte of a multibyte name leaves invalid
        // UTF-8 in the unterminated final record.
        let mut torn = good.clone();
        torn.extend_from_slice(
            format!(
                "{{\"op\":\"set\",\"owner\":\"{OWNER}\",\"account\":\"{CAROL}\",\"name\":\"Jos"
            )
            .as_bytes(),
        );
        torn.push(0xc3); // First byte of "é".
        std::fs::write(&path, torn).unwrap();
        let mut store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("José"));
        assert!(store.get(OWNER, CAROL).is_none());
        // The torn bytes are truncated, so the next append is not glued
        // onto them and replays cleanly on the next open.
        assert_eq!(std::fs::read(&path).unwrap(), good);
        store.set(OWNER, CAROL, "Carol", names()).unwrap();
        drop(store);
        let store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("José"));
        assert_eq!(store.get(OWNER, CAROL), Some("Carol"));
    }

    #[test]
    fn a_parseable_torn_final_line_is_also_dropped() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("petnames.jsonl");
        let mut store = Petnames::open(&path).unwrap();
        store.set(OWNER, ALICE, "Ali", names()).unwrap();
        drop(store);
        let good = std::fs::read_to_string(&path).unwrap();

        // A healthy write produces a complete record; remove only its final
        // newline to simulate a crash after the JSON bytes reached disk.
        let scratch = TempDir::new().unwrap();
        let mut other = Petnames::open(&scratch.path().join("petnames.jsonl")).unwrap();
        other.set(OWNER, CAROL, "Carol", names()).unwrap();
        drop(other);
        let torn = std::fs::read_to_string(scratch.path().join("petnames.jsonl")).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(torn.trim_end_matches('\n').as_bytes())
            .unwrap();
        drop(file);

        let mut store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Ali"));
        assert!(store.get(OWNER, CAROL).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), good);

        // Truncation ensures the next record starts on its own line and
        // survives another open.
        store.set(OWNER, CAROL, "Carol", names()).unwrap();
        drop(store);
        let store = Petnames::open(&path).unwrap();
        assert_eq!(store.get(OWNER, ALICE), Some("Ali"));
        assert_eq!(store.get(OWNER, CAROL), Some("Carol"));
    }

    #[test]
    fn a_petname_is_trimmed_and_bounded() {
        assert_eq!(normalize_name("  Mom  ").unwrap(), "Mom");
        assert!(normalize_name("   ").is_err());
        assert!(normalize_name(&"x".repeat(65)).is_err());
        assert!(normalize_name("a\tb").is_err());
    }

    #[test]
    fn a_petname_is_shown_and_an_alleged_name_is_marked_unverified() {
        let contacts = [
            Contact {
                id: ALICE,
                alleged: "Alice Smith",
                petname: Some("Mom"),
            },
            Contact {
                id: BOB,
                alleged: "Bob",
                petname: None,
            },
        ];
        assert_eq!(
            labels(&contacts),
            vec![
                Label::Petname("Mom".to_owned()),
                Label::Alleged {
                    name: "Bob".to_owned(),
                    fingerprint: "bb22bb".to_owned(),
                },
            ]
        );
        assert_eq!(labels(&contacts)[1].text(), "Bob (unverified bb22bb)");
    }

    #[test]
    fn two_contacts_sharing_a_petname_both_get_a_fingerprint() {
        let contacts = [
            Contact {
                id: ALICE,
                alleged: "Alice",
                petname: Some("Sam"),
            },
            Contact {
                id: BOB,
                alleged: "Bob",
                petname: Some("sam"),
            },
            Contact {
                id: CAROL,
                alleged: "Carol",
                petname: Some("Dana"),
            },
        ];
        let shown = labels(&contacts);
        assert_eq!(
            shown[0],
            Label::SharedPetname {
                name: "Sam".to_owned(),
                fingerprint: "aa11aa".to_owned(),
            }
        );
        assert_eq!(shown[0].text(), "Sam aa11aa");
        assert_eq!(shown[1].text(), "sam bb22bb");
        assert_eq!(shown[2], Label::Petname("Dana".to_owned()));
    }

    #[test]
    fn the_skeleton_maps_look_alikes_together() {
        assert_eq!(skeleton("PayPa1"), skeleton("PayPal"));
        assert_eq!(skeleton("Rnoon"), skeleton("moon"));
        assert_ne!(skeleton("Carol"), skeleton("Bob"));
    }

    #[test]
    fn test_the_skeleton_maps_capital_i_and_eight_together() {
        // #2069: fold() lowercases I to i before the map, so the i class
        // must land on l or PayPaI slips past the guard that refuses
        // PayPa1; 8 maps to b like the other mapped digits.
        assert_eq!(skeleton("PayPaI"), skeleton("PayPal"));
        assert_eq!(skeleton("AIice"), skeleton("Alice"));
        assert_eq!(skeleton("8ob"), skeleton("Bob"));
    }

    #[test]
    fn test_skeleton_colliding_petnames_both_get_a_fingerprint() {
        // #2069: labels() keys collisions on skeleton(), so stored
        // petnames that differ only by a look-alike (PayPal vs PayPaI)
        // render with fingerprints instead of identically.
        let contacts = [
            Contact {
                id: ALICE,
                alleged: "Alice",
                petname: Some("PayPal"),
            },
            Contact {
                id: BOB,
                alleged: "Bob",
                petname: Some("PayPaI"),
            },
            Contact {
                id: CAROL,
                alleged: "Carol",
                petname: Some("Dana"),
            },
        ];
        let shown = labels(&contacts);
        assert_eq!(
            shown[0],
            Label::SharedPetname {
                name: "PayPal".to_owned(),
                fingerprint: "aa11aa".to_owned(),
            }
        );
        assert_eq!(shown[1].text(), "PayPaI bb22bb");
        assert_eq!(shown[2], Label::Petname("Dana".to_owned()));
    }

    #[test]
    fn format_characters_are_refused_by_normalize() {
        // Every codepoint the issue names, plus one per Cf range the
        // category check must cover in full (task 1875: the full
        // category, not only the named codepoints).
        for bad in [
            "Pay\u{200B}Pal",
            "Pay\u{202A}Pal",
            "Pay\u{202E}Pal",
            "Pay\u{061C}Pal",
            "Pay\u{2060}Pal",
            "Pay\u{FEFF}Pal",
            "Pay\u{00AD}Pal",
            "Pay\u{0600}Pal",
            "Pay\u{180E}Pal",
            "Pay\u{FFF9}Pal",
            "Pay\u{E0001}Pal",
            "Pay\u{E0041}Pal",
            "Pay\u{1D17A}Pal",
        ] {
            assert!(normalize_name(bad).is_err(), "{bad:?} must be refused");
        }
        // Ordinary punctuation and spaces are unaffected.
        assert!(normalize_name("Bo b-Real_O'Neil!").is_ok());
    }

    #[test]
    fn a_format_character_spoof_is_refused_by_set() {
        let alleged = [(ALICE, "PayPal"), (BOB, "Bob")];
        let mut store = Petnames::new();
        for spoof in ["PayPal\u{200B}", "PayPal\u{2060}", "Pay\u{202E}Pal"] {
            let error = store.set(OWNER, CAROL, spoof, alleged).unwrap_err();
            assert!(
                matches!(refusal(&error), Some(Refusal::Conflict(_)))
                    || store.get(OWNER, CAROL).is_none(),
                "{spoof:?} must not be stored"
            );
            assert!(store.get(OWNER, CAROL).is_none());
        }
    }

    #[test]
    fn a_stored_format_character_name_cannot_spoof_via_comparison() {
        // Pre-fix data: a petname stored with Cf in it. Inserted
        // directly, bypassing normalize_name as the old code allowed.
        let mut store = Petnames::new();
        store.names.insert(
            (OWNER.to_owned(), ALICE.to_owned()),
            "PayPal\u{200B}".to_owned(),
        );
        // fold/skeleton strip Cf, so the stored name compares equal to
        // the clean spelling and a second contact cannot take it, and
        // the clean spelling cannot be set against it either.
        assert_eq!(fold("PayPal\u{200B}"), fold("PayPal"));
        assert_eq!(skeleton("PayPal\u{200B}"), skeleton("PayPal"));
        let alleged = [(BOB, "Bob")];
        let error = store.set(OWNER, BOB, "PayPal", alleged).unwrap_err();
        assert!(matches!(refusal(&error), Some(Refusal::Conflict(_))));
    }
}
