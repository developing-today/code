//! Admission locks and account tags for the world handle (#21488).

use super::*;

use id_caps::admission_lock::{LockExpr, Verb};

impl WorldHandle {
    /// Send `command` built around a fresh reply channel and await the
    /// actor's answer.
    async fn ask_admission<T>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<T>>) -> WorldCommand,
        what: &'static str,
    ) -> Result<T> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(command(reply))
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .with_context(|| format!("world actor dropped the {what} response"))?
    }

    /// Set the world's admission lock for `verb` (#21488). `authority`
    /// must hold the `EDIT_LOCKS` power. Returns the lock's new version.
    ///
    /// # Errors
    ///
    /// A missing power, an invalid lock, or a journal failure.
    pub async fn set_world_lock(
        &self,
        authority: Authority,
        verb: Verb,
        lock: LockExpr,
    ) -> Result<u64> {
        self.ask_admission(
            |reply| WorldCommand::SetWorldLock {
                authority,
                verb,
                lock,
                reply,
            },
            "lock set",
        )
        .await
    }

    /// Clear the world's admission lock for `verb` (#21488). `authority`
    /// must hold the `EDIT_LOCKS` power. Returns `false` when the verb had
    /// no lock.
    ///
    /// # Errors
    ///
    /// A missing power or a journal failure.
    pub async fn clear_world_lock(&self, authority: Authority, verb: Verb) -> Result<bool> {
        self.ask_admission(
            |reply| WorldCommand::ClearWorldLock {
                authority,
                verb,
                reply,
            },
            "lock clear",
        )
        .await
    }

    /// The world's admission locks (#21488). `authority` must hold the
    /// `SEE_LOCKS` power.
    ///
    /// # Errors
    ///
    /// A missing power.
    pub async fn world_locks(&self, authority: Authority) -> Result<Vec<WorldLockInfo>> {
        self.ask_admission(
            |reply| WorldCommand::WorldLocks { authority, reply },
            "lock list",
        )
        .await
    }

    /// Dry-run the world's `verb` lock against the account `subject`
    /// (#21488 slice 4b). `authority` must hold the `SEE_LOCKS` power.
    /// `scopes` stands in for a presented chain's scopes, for `scope`
    /// atoms. Changes nothing.
    ///
    /// # Errors
    ///
    /// A missing power or an unknown account.
    pub async fn test_world_lock(
        &self,
        authority: Authority,
        verb: Verb,
        subject: impl Into<String>,
        scopes: Option<WorldScopes>,
    ) -> Result<LockTest> {
        let subject = subject.into();
        self.ask_admission(
            |reply| WorldCommand::TestWorldLock {
                authority,
                verb,
                subject,
                scopes,
                reply,
            },
            "lock test",
        )
        .await
    }

    /// Put `tag` on the account `subject` (#21488). `authority` must hold
    /// the `TAG` power, or `MUTE` for the `muted` tag. Returns `false`
    /// when the account already carries it.
    ///
    /// # Errors
    ///
    /// A missing power, an unknown account, a bad tag, or a journal
    /// failure.
    pub async fn add_tag(
        &self,
        authority: Authority,
        subject: impl Into<String>,
        tag: impl Into<String>,
    ) -> Result<bool> {
        let (subject, tag) = (subject.into(), tag.into());
        self.ask_admission(
            |reply| WorldCommand::AddTag {
                authority,
                subject,
                tag,
                reply,
            },
            "tag add",
        )
        .await
    }

    /// Take `tag` off the account `subject` (#21488), under the same power
    /// as adding it. Returns `false` when the account does not carry it.
    ///
    /// # Errors
    ///
    /// A missing power or a journal failure.
    pub async fn remove_tag(
        &self,
        authority: Authority,
        subject: impl Into<String>,
        tag: impl Into<String>,
    ) -> Result<bool> {
        let (subject, tag) = (subject.into(), tag.into());
        self.ask_admission(
            |reply| WorldCommand::RemoveTag {
                authority,
                subject,
                tag,
                reply,
            },
            "tag remove",
        )
        .await
    }
}
