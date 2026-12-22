//! Client calls for admission locks and account tags (#21488 slice 4a).
//!
//! Each call opens with one admin frame carrying the world's admin token
//! and reads the host's single reply.

use anyhow::{Context, Result, bail};

use super::WorldClient;

fn validate_admission_reply(
    reply: serde_json::Value,
    expected: &str,
    refused: &str,
) -> Result<serde_json::Value> {
    if reply["type"] != expected {
        bail!("{}", reply["message"].as_str().unwrap_or(refused));
    }
    Ok(reply)
}

fn extract_lock_version(reply: &serde_json::Value) -> Result<u64> {
    reply["version"]
        .as_u64()
        .context("host sent no lock version")
}

fn extract_cleared_flag(reply: &serde_json::Value) -> Result<bool> {
    reply["cleared"]
        .as_bool()
        .context("host sent no cleared flag")
}

fn extract_locks_array(reply: &mut serde_json::Value) -> Result<Vec<serde_json::Value>> {
    match reply["locks"].take() {
        serde_json::Value::Array(locks) => Ok(locks),
        _ => bail!("host sent no lock list"),
    }
}

fn strip_lock_test_envelope(mut reply: serde_json::Value) -> serde_json::Value {
    if let Some(fields) = reply.as_object_mut() {
        fields.remove("type");
        fields.remove("world");
    }
    reply
}

fn extract_changed_flag(reply: &serde_json::Value) -> Result<bool> {
    reply["changed"]
        .as_bool()
        .context("host sent no changed flag")
}

fn build_tag_frame(admin_token: &str, subject: &str, tag: &str, add: bool) -> serde_json::Value {
    serde_json::json!({
        "type": if add { "add_tag" } else { "remove_tag" },
        "admin_token": admin_token,
        "subject": subject,
        "tag": tag,
    })
}

impl WorldClient {
    /// Send one admission frame and return the reply, which must have
    /// the `expected` type; otherwise fail with the host's message or
    /// `refused`.
    async fn admission_request(
        &mut self,
        frame: serde_json::Value,
        expected: &str,
        refused: &str,
    ) -> Result<serde_json::Value> {
        self.send_json(&frame).await?;
        let reply = self
            .recv_json()
            .await?
            .context("host closed without replying")?;
        validate_admission_reply(reply, expected, refused)
    }

    /// Set the world's admission lock for `verb` (`enter`, `use`,
    /// `speak`, `build` or `delegate`). `lock` is the lock expression in
    /// its JSON form, such as `{"not": {"tag": "muted"}}`. Returns the
    /// lock's new version.
    ///
    /// # Errors
    ///
    /// Fails with the host's message if the token is refused or the lock
    /// is invalid.
    pub async fn set_world_lock(
        &mut self,
        admin_token: &str,
        verb: &str,
        lock: &serde_json::Value,
    ) -> Result<u64> {
        let reply = self
            .admission_request(
                serde_json::json!({
                    "type": "set_world_lock",
                    "admin_token": admin_token,
                    "verb": verb,
                    "lock": lock,
                }),
                "world_lock",
                "host refused the lock",
            )
            .await?;
        extract_lock_version(&reply)
    }

    /// Clear the world's admission lock for `verb`. Returns `false` when
    /// the verb had no lock.
    ///
    /// # Errors
    ///
    /// Fails with the host's message if the token is refused.
    pub async fn clear_world_lock(&mut self, admin_token: &str, verb: &str) -> Result<bool> {
        let reply = self
            .admission_request(
                serde_json::json!({
                    "type": "clear_world_lock",
                    "admin_token": admin_token,
                    "verb": verb,
                }),
                "world_lock_cleared",
                "host refused to clear the lock",
            )
            .await?;
        extract_cleared_flag(&reply)
    }

    /// The world's admission locks, each `{verb, lock, version}`.
    ///
    /// # Errors
    ///
    /// Fails with the host's message if the token is refused.
    pub async fn world_locks(&mut self, admin_token: &str) -> Result<Vec<serde_json::Value>> {
        let mut reply = self
            .admission_request(
                serde_json::json!({
                    "type": "get_world_locks",
                    "admin_token": admin_token,
                }),
                "world_locks",
                "host refused to list locks",
            )
            .await?;
        extract_locks_array(&mut reply)
    }

    /// Dry-run the world's `verb` lock against the account `subject`
    /// (#21488 slice 4b). `scopes` stands in for a presented capability's
    /// scopes, for `scope` atoms. Returns the host's
    /// `{verb, subject, locked, admitted, deciding}` answer.
    ///
    /// # Errors
    ///
    /// Fails with the host's message if the token is refused, the account
    /// is unknown or a scope name is unknown.
    pub async fn test_world_lock(
        &mut self,
        admin_token: &str,
        verb: &str,
        subject: &str,
        scopes: Option<&[String]>,
    ) -> Result<serde_json::Value> {
        let reply = self
            .admission_request(
                serde_json::json!({
                    "type": "test_world_lock",
                    "admin_token": admin_token,
                    "verb": verb,
                    "subject": subject,
                    "scopes": scopes,
                }),
                "world_lock_test",
                "host refused the lock test",
            )
            .await?;
        Ok(strip_lock_test_envelope(reply))
    }

    /// Put `tag` on the account `subject`, or take it off when `add` is
    /// `false`. Returns whether this call changed the account's tags.
    ///
    /// # Errors
    ///
    /// Fails with the host's message if the token is refused, the account
    /// is unknown or the tag is invalid.
    pub async fn set_tag(
        &mut self,
        admin_token: &str,
        subject: &str,
        tag: &str,
        add: bool,
    ) -> Result<bool> {
        let reply = self
            .admission_request(
                build_tag_frame(admin_token, subject, tag, add),
                "tag",
                "host refused the tag change",
            )
            .await?;
        extract_changed_flag(&reply)
    }
}
