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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn validate_admission_reply_matches_type_or_surfaces_message_or_fallback(
            expected in "[a-z_]{1,24}",
            actual in "[a-z_]{1,24}",
            message in prop::option::of("[a-zA-Z0-9 ._-]{1,48}"),
            refused in "[a-zA-Z0-9 ._-]{1,32}",
        ) {
            let reply = match &message {
                Some(msg) => serde_json::json!({ "type": actual, "message": msg }),
                None => serde_json::json!({ "type": actual }),
            };
            let outcome = validate_admission_reply(reply.clone(), &expected, &refused);
            if actual == expected {
                prop_assert_eq!(outcome.unwrap(), reply);
            } else {
                let err_text = outcome.unwrap_err().to_string();
                let expected_err = message.as_deref().unwrap_or(&refused);
                prop_assert_eq!(err_text, expected_err);
            }
        }

        #[test]
        fn extractors_parse_valid_scalars_and_reject_missing_fields(
            version in any::<u64>(),
            cleared in any::<bool>(),
            changed in any::<bool>(),
            lock_count in 0_usize..16,
        ) {
            prop_assert_eq!(
                extract_lock_version(&serde_json::json!({ "version": version })).unwrap(),
                version
            );
            prop_assert!(extract_lock_version(&serde_json::json!({})).is_err(), "missing version must fail");

            prop_assert_eq!(
                extract_cleared_flag(&serde_json::json!({ "cleared": cleared })).unwrap(),
                cleared
            );
            prop_assert!(extract_cleared_flag(&serde_json::json!({})).is_err(), "missing cleared flag must fail");

            prop_assert_eq!(
                extract_changed_flag(&serde_json::json!({ "changed": changed })).unwrap(),
                changed
            );
            prop_assert!(extract_changed_flag(&serde_json::json!({})).is_err(), "missing changed flag must fail");

            let items: Vec<serde_json::Value> = (0..lock_count)
                .map(|i| serde_json::json!({ "verb": format!("v{i}") }))
                .collect();
            let mut reply = serde_json::json!({ "locks": items });
            let extracted = extract_locks_array(&mut reply).unwrap();
            prop_assert_eq!(extracted.len(), lock_count);
            prop_assert!(extract_locks_array(&mut serde_json::json!({ "locks": "not-an-array" })).is_err(), "non-array locks must fail");
        }

        #[test]
        fn strip_lock_test_envelope_removes_only_type_and_world(
            verb in "[a-z]{1,12}",
            subject in "[a-z0-9_-]{1,24}",
            world in "[a-z0-9_-]{1,24}",
            admitted in any::<bool>(),
        ) {
            let reply = serde_json::json!({
                "type": "world_lock_test",
                "world": world,
                "verb": verb,
                "subject": subject,
                "admitted": admitted,
            });
            let stripped = strip_lock_test_envelope(reply);
            let obj = stripped.as_object().unwrap();
            prop_assert!(!obj.contains_key("type"));
            prop_assert!(!obj.contains_key("world"));
            prop_assert_eq!(obj.get("verb").and_then(serde_json::Value::as_str), Some(verb.as_str()));
            prop_assert_eq!(obj.get("subject").and_then(serde_json::Value::as_str), Some(subject.as_str()));
            prop_assert_eq!(obj.get("admitted").and_then(serde_json::Value::as_bool), Some(admitted));
        }

        #[test]
        fn build_tag_frame_selects_add_or_remove_type(
            admin_token in "[a-zA-Z0-9_-]{1,32}",
            subject in "[a-z0-9_-]{1,24}",
            tag in "[a-z0-9_-]{1,24}",
            add in any::<bool>(),
        ) {
            let frame = build_tag_frame(&admin_token, &subject, &tag, add);
            prop_assert_eq!(
                frame["type"].as_str(),
                Some(if add { "add_tag" } else { "remove_tag" })
            );
            prop_assert_eq!(frame["admin_token"].as_str(), Some(admin_token.as_str()));
            prop_assert_eq!(frame["subject"].as_str(), Some(subject.as_str()));
            prop_assert_eq!(frame["tag"].as_str(), Some(tag.as_str()));
        }
    }
}
