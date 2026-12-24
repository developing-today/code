//! Admission locks and account tags (#21488, design
//! `doc/2026-12-09_design_id21488_admission_locks_powers.md`).
//!
//! A lock narrows one verb's scope: the scope check in `authorize` runs
//! first, and only an agent it admits is asked the lock. This module keeps
//! the world domain's locks and the tags the world has put on accounts,
//! replays and re-emits them, and builds the fact snapshot a lock is
//! evaluated against. Parcel and room domains come with #6015's parcel
//! records; until then a lock names the `world` domain only.

use super::*;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, LockResolver, Verb, decode_key_hex, evaluate,
    validate_lock, validate_references, validate_stored_lock,
};

/// The one domain locks name until parcels and rooms land (#6015).
pub const WORLD_LOCK_DOMAIN: &str = "world";

/// Tags one account may carry.
pub(crate) const MAX_TAGS_PER_ACCOUNT: usize = 32;

/// A stored lock and its version (1 at create, +1 per edit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredLock {
    pub(crate) lock: LockExpr,
    pub(crate) version: u64,
}

/// The world's locks as a resolver for indirect `lock` atoms. A reference
/// to any other domain resolves to nothing, which evaluates to false.
struct WorldLocks<'a>(&'a BTreeMap<Verb, StoredLock>);

impl LockResolver for WorldLocks<'_> {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        if domain == WORLD_LOCK_DOMAIN {
            self.0.get(&verb).map(|stored| &stored.lock)
        } else {
            None
        }
    }
}

/// Whether `lock` names the all-zero key. Guests and accounts with no key
/// carry that key in their facts, so a lock naming it would admit them.
fn names_zero_key(lock: &LockExpr) -> bool {
    match lock {
        LockExpr::AllOf(kids) | LockExpr::AnyOf(kids) => kids.iter().any(names_zero_key),
        LockExpr::Not(kid) => names_zero_key(kid),
        LockExpr::Key(key) => decode_key_hex(key) == Some([0; 32]),
        _ => false,
    }
}

/// The refusal for a world lock: it names the verb and the domain, never
/// the lock's contents.
const fn lock_refusal(verb: Verb) -> &'static str {
    match verb {
        Verb::Enter => "the world enter lock refuses this agent",
        Verb::Use => "the world use lock refuses this agent",
        Verb::Speak => "the world speak lock refuses this agent",
        Verb::Build => "the world build lock refuses this agent",
        Verb::Delegate => "the world delegate lock refuses this agent",
    }
}

/// A tag is a short, non-empty name with no control characters.
fn check_tag(tag: &str) -> Result<()> {
    ensure!(!tag.is_empty(), "a tag must not be empty");
    ensure!(
        tag.len() <= id_caps::admission_lock::MAX_NAME_BYTES,
        "a tag is at most {} bytes",
        id_caps::admission_lock::MAX_NAME_BYTES
    );
    ensure!(
        !tag.chars().any(char::is_control),
        "a tag must not contain control characters"
    );
    Ok(())
}

impl WorldCore {
    /// Check a lock's own shape, live and on replay: the domain is
    /// `world`, the lock is well formed and it names no zero key. `validate`
    /// is the well-formedness check: [`validate_lock`] for a lock being set,
    /// [`validate_stored_lock`] for one already in the journal.
    fn validate_lock_shape(
        domain: &str,
        lock: &LockExpr,
        validate: fn(&LockExpr) -> Result<(), LockError>,
    ) -> Result<()> {
        ensure!(
            domain == WORLD_LOCK_DOMAIN,
            "locks name the {WORLD_LOCK_DOMAIN:?} domain only, not {domain:?}"
        );
        validate(lock).map_err(|error| anyhow::anyhow!("{error} ({})", error.code()))?;
        ensure!(
            !names_zero_key(lock),
            "a lock may not name the all-zero key"
        );
        Ok(())
    }

    /// Check a lock before it is set live for `verb` in `domain`: its
    /// shape, and that its indirect references stay acyclic and within the
    /// hop budget once it replaces the verb's current lock.
    ///
    /// Replay checks the shape only. Every live save keeps the stored locks
    /// acyclic, but the hop budget depends on the order locks were saved
    /// in, and a checkpoint re-emits them in verb order; evaluation bounds
    /// hops on its own, so a longer chain only fails closed.
    pub(crate) fn validate_admission_lock(
        &self,
        domain: &str,
        verb: Verb,
        lock: &LockExpr,
    ) -> Result<()> {
        Self::validate_lock_shape(domain, lock, validate_lock)?;
        let mut locks: BTreeMap<LockRef, LockExpr> = self
            .admission_locks
            .iter()
            .map(|(&verb, stored)| {
                (
                    LockRef {
                        domain: WORLD_LOCK_DOMAIN.to_owned(),
                        verb,
                    },
                    stored.lock.clone(),
                )
            })
            .collect();
        let at = LockRef {
            domain: WORLD_LOCK_DOMAIN.to_owned(),
            verb,
        };
        locks.insert(at.clone(), lock.clone());
        validate_references(&at, lock, &locks)
            .map_err(|error| anyhow::anyhow!("{error} ({})", error.code()))?;
        Ok(())
    }

    /// The world's lock for `verb`, with its version.
    #[must_use]
    pub(crate) fn admission_lock(&self, verb: Verb) -> Option<&StoredLock> {
        self.admission_locks.get(&verb)
    }

    /// The version the next lock set for `verb` carries.
    #[must_use]
    pub(crate) fn next_lock_version(&self, verb: Verb) -> u64 {
        self.admission_locks
            .get(&verb)
            .map_or(1, |stored| stored.version.saturating_add(1))
    }

    /// The tags the world has put on `subject`.
    #[must_use]
    pub fn tags_of(&self, subject: &str) -> BTreeSet<String> {
        self.tags.get(subject).cloned().unwrap_or_default()
    }

    /// Replay a [`JournalEntry::LockSet`]: the lock must be valid and its
    /// version must be newer than the verb's current one. A live set
    /// always takes the next version; a checkpoint re-emits a lock once,
    /// at the version it had.
    pub(crate) fn restore_lock_set(
        &mut self,
        domain: &str,
        verb: Verb,
        lock: LockExpr,
        version: u64,
    ) -> Result<()> {
        Self::validate_lock_shape(domain, &lock, validate_stored_lock)?;
        let current = self
            .admission_locks
            .get(&verb)
            .map_or(0, |stored| stored.version);
        ensure!(
            version > current,
            "journal sets the {verb} lock at version {version}, not after {current}"
        );
        self.admission_locks
            .insert(verb, StoredLock { lock, version });
        Ok(())
    }

    /// Replay a [`JournalEntry::LockCleared`]: there must be a lock to clear.
    pub(crate) fn restore_lock_clear(&mut self, domain: &str, verb: Verb) -> Result<()> {
        ensure!(
            domain == WORLD_LOCK_DOMAIN,
            "journal clears a lock in unknown domain {domain:?}"
        );
        ensure!(
            self.admission_locks.remove(&verb).is_some(),
            "journal clears the {verb} lock, which is not set"
        );
        Ok(())
    }

    /// Replay a [`JournalEntry::TagAdded`]: the tag must be new.
    pub(crate) fn restore_tag_add(&mut self, subject: String, tag: String) -> Result<()> {
        ensure!(!subject.is_empty(), "journal tags an empty account");
        check_tag(&tag)?;
        let tags = self.tags.entry(subject).or_default();
        ensure!(
            tags.len() < MAX_TAGS_PER_ACCOUNT,
            "an account carries at most {MAX_TAGS_PER_ACCOUNT} tags"
        );
        ensure!(
            tags.insert(tag),
            "journal adds a tag the account already has"
        );
        Ok(())
    }

    /// Replay a [`JournalEntry::TagRemoved`]: the account must carry the tag.
    pub(crate) fn restore_tag_remove(&mut self, subject: &str, tag: &str) -> Result<()> {
        let removed = self
            .tags
            .get_mut(subject)
            .is_some_and(|tags| tags.remove(tag));
        ensure!(removed, "journal removes a tag the account does not have");
        if self.tags.get(subject).is_some_and(BTreeSet::is_empty) {
            self.tags.remove(subject);
        }
        Ok(())
    }

    /// Check `tag` for a live add, and that `subject` has room for it.
    pub(crate) fn check_new_tag(&self, subject: &str, tag: &str) -> Result<()> {
        check_tag(tag)?;
        ensure!(
            self.tags
                .get(subject)
                .is_none_or(|tags| tags.len() < MAX_TAGS_PER_ACCOUNT),
            "an account carries at most {MAX_TAGS_PER_ACCOUNT} tags"
        );
        Ok(())
    }

    /// The locks and tags a checkpoint re-emits, so compaction keeps them.
    /// Re-emitted locks keep their versions and authors are dropped: a
    /// checkpoint records state, the audit trail stays in the history.
    pub(crate) fn admission_entries(&self) -> Vec<JournalEntry> {
        let mut entries = Vec::new();
        for (&verb, stored) in &self.admission_locks {
            entries.push(JournalEntry::LockSet {
                domain: WORLD_LOCK_DOMAIN.to_owned(),
                verb,
                lock: stored.lock.clone(),
                version: stored.version,
                by: None,
                at_ms: None,
            });
        }
        for (subject, tags) in &self.tags {
            for tag in tags {
                entries.push(JournalEntry::TagAdded {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: None,
                    at_ms: None,
                });
            }
        }
        entries
    }

    /// The facts the world holds about `participant_id`'s agent, for a lock
    /// evaluated with the capability chain's effective `scopes`.
    ///
    /// The agent is the capability's account. Its id is its key when the
    /// account signed up with one, and its other keys are listed. A guest
    /// capability, or an account whose id is no key, carries the all-zero
    /// key, which no lock may name. Roles are the directory's: `moderator`
    /// for a directory moderator. Writer sets are not world state yet, so a
    /// `member` atom fails closed.
    pub(crate) fn admission_facts(
        &self,
        participant_id: u64,
        scopes: WorldScopes,
    ) -> AdmissionFacts {
        match self
            .capabilities
            .get(&participant_id)
            .and_then(|record| record.subject.as_deref())
        {
            Some(subject) => self.account_facts(subject, Some(scopes)),
            None => AdmissionFacts {
                scopes: Some(scopes),
                ..AdmissionFacts::default()
            },
        }
    }

    /// The facts the world holds about the account `subject`, as
    /// [`Self::admission_facts`] builds them for a capability on it.
    /// `scopes` stands in for a presented chain's scopes; `None` fails
    /// every `scope` atom.
    pub(crate) fn account_facts(
        &self,
        subject: &str,
        scopes: Option<WorldScopes>,
    ) -> AdmissionFacts {
        let mut facts = AdmissionFacts {
            scopes,
            ..AdmissionFacts::default()
        };
        let directory = self.directory();
        if let Some(account) = directory.account(subject) {
            if let Some(key) = decode_key_hex(&account.id) {
                facts.agent = key;
            }
            facts.keys = account
                .keys
                .iter()
                .filter_map(|key| decode_key_hex(key))
                .collect();
        }
        if directory.is_moderator(subject) {
            facts.roles.insert("moderator".to_owned());
        }
        facts.tags = self.tags_of(subject);
        facts
    }

    /// Dry-run the world's `verb` lock against the account `subject`
    /// (#21488 slice 4b): what the lock alone would decide, without the
    /// scope check that runs before it in `authorize`. A verb with no
    /// lock admits.
    #[must_use]
    pub(crate) fn test_admission_lock(
        &self,
        subject: &str,
        verb: Verb,
        scopes: Option<WorldScopes>,
    ) -> LockTest {
        let Some(stored) = self.admission_locks.get(&verb) else {
            return LockTest {
                locked: false,
                admitted: true,
                deciding: None,
            };
        };
        let facts = self.account_facts(subject, scopes);
        let decision = evaluate(&stored.lock, &facts, &WorldLocks(&self.admission_locks));
        LockTest {
            locked: true,
            admitted: decision.admitted,
            deciding: decision.deciding,
        }
    }

    /// Ask the world's locks whether `participant_id` may use `required`:
    /// every verb whose scope `required` names is asked its lock, and a
    /// missing lock admits. Runs after the scope check, so a lock only
    /// ever narrows. The refusal names the verb and the domain, never the
    /// lock's contents.
    pub(crate) fn check_admission_locks(
        &self,
        participant_id: u64,
        required: WorldScopes,
        scopes: WorldScopes,
    ) -> Result<()> {
        if self.admission_locks.is_empty() {
            return Ok(());
        }
        let mut facts = None;
        for verb in Verb::ALL {
            if !required.contains(verb.scope()) {
                continue;
            }
            let Some(stored) = self.admission_locks.get(&verb) else {
                continue;
            };
            let facts = facts.get_or_insert_with(|| self.admission_facts(participant_id, scopes));
            let decision = evaluate(&stored.lock, facts, &WorldLocks(&self.admission_locks));
            if !decision.admitted {
                return Err(CapabilityDenied::new(lock_refusal(verb)).into());
            }
        }
        Ok(())
    }
}
