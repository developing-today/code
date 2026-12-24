//! `id moderation`: sign, inspect and resolve `id.label/1` moderation
//! labels from local files (#21550).
//!
//! Labels are advisory. These commands read and write only the files they
//! are given; nothing is published, sent to peers, hidden or deleted.

use std::io::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use ed25519_dalek::SigningKey;
use id_core::graph::moderation_label::{
    Label, LabelAction, LabelFields, LabelSubscriptions, Resolution,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::hex::hex_encode;
use id_core::signed_envelope::Envelope;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::cli::ModerationCommand;

/// Run a moderation command.
///
/// # Errors
///
/// A file cannot be read or written, an argument is malformed, or a label
/// does not sign or verify.
pub fn cmd_moderation(command: ModerationCommand, json: bool) -> Result<()> {
    match command {
        ModerationCommand::Sign {
            key,
            target,
            value,
            hash,
            retract,
            reason,
            created,
            expires,
            out,
        } => {
            let key = read_key_file(&key)?;
            let fields = LabelFields {
                target_uri: target,
                target_hash: hash.as_deref().map(parse_hex32).transpose()?,
                val: value,
                neg: retract,
                reason_cat: reason,
                cts: created.map_or_else(unix_now, Ok)?,
                exp: expires,
            };
            let label = sign(&key, fields, &out)?;
            print_label(&label, &out, json)
        }
        ModerationCommand::Inspect { file } => {
            let label = read_label(&file)?;
            print_label(&label, &file, json)
        }
        ModerationCommand::Resolve {
            subscriptions,
            target,
            hash,
            now,
            labels,
        } => {
            let subscriptions = read_subscriptions(&subscriptions)?;
            let hash = hash.as_deref().map(parse_hex32).transpose()?;
            let now = now.map_or_else(unix_now, Ok)?;
            let mut verified = Vec::new();
            let mut rejected = Vec::new();
            for path in &labels {
                match read_label(path) {
                    Ok(label) => verified.push(label),
                    Err(error) => rejected.push((path.display().to_string(), format!("{error:#}"))),
                }
            }
            let resolution = subscriptions.resolve(&target, hash.as_ref(), &verified, now);
            print_resolution(&target, &resolution, &rejected, json)
        }
    }
}

/// Signs a label with `key` and writes its envelope to `out`, which must not
/// exist yet.
fn sign(key: &SigningKey, fields: LabelFields, out: &Path) -> Result<Label> {
    let src = key.verifying_key().to_bytes();
    let label = Label::new(src, fields).map_err(|error| anyhow!("invalid label: {error}"))?;
    let envelope = label
        .sign(&hex_encode(&src), key)
        .map_err(|error| anyhow!("could not sign the label: {error}"))?;
    let bytes = envelope
        .canonical_bytes()
        .map_err(|error| anyhow!("could not encode the label envelope: {error}"))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .with_context(|| format!("could not create {} (it must not exist yet)", out.display()))?;
    file.write_all(&bytes)
        .with_context(|| format!("could not write {}", out.display()))?;
    Ok(label)
}

/// Reads and verifies one label envelope file.
fn read_label(path: &Path) -> Result<Label> {
    let bytes =
        std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let envelope = Envelope::decode(&bytes)
        .map_err(|error| anyhow!("{} is not a label envelope: {error}", path.display()))?;
    Label::verify(&envelope, &ProfileDispatch::default())
        .map_err(|error| anyhow!("{} does not verify: {error}", path.display()))
}

/// Reads a subscriptions JSON file (see `id moderation resolve --help`).
fn read_subscriptions(path: &Path) -> Result<LabelSubscriptions> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("could not read {}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    parse_subscriptions(&value).with_context(|| format!("in {}", path.display()))
}

fn parse_subscriptions(value: &Value) -> Result<LabelSubscriptions> {
    let Some(object) = value.as_object() else {
        bail!("subscriptions must be a JSON object");
    };
    let mut subscriptions = LabelSubscriptions::new();
    for (key, entry) in object {
        match key.as_str() {
            "clock_skew_secs" => {
                subscriptions.clock_skew_secs = entry
                    .as_u64()
                    .ok_or_else(|| anyhow!("clock_skew_secs must be a whole number of seconds"))?;
            }
            "labelers" => {
                let Some(labelers) = entry.as_object() else {
                    bail!("labelers must be an object keyed by labeler key");
                };
                for (labeler, values) in labelers {
                    let labeler_key =
                        parse_hex32(labeler).with_context(|| format!("labeler key {labeler:?}"))?;
                    let Some(values) = values.as_object() else {
                        bail!("labeler {labeler} must map values to actions");
                    };
                    subscriptions.follow(labeler_key);
                    for (val, action) in values {
                        let action = parse_action(action)
                            .with_context(|| format!("labeler {labeler} value {val:?}"))?;
                        subscriptions
                            .map(labeler_key, val, action)
                            .map_err(|error| anyhow!("labeler {labeler} value {val:?}: {error}"))?;
                    }
                }
            }
            other => bail!("unknown subscriptions field {other:?}"),
        }
    }
    Ok(subscriptions)
}

fn parse_action(action: &Value) -> Result<LabelAction> {
    action
        .as_str()
        .and_then(LabelAction::parse)
        .ok_or_else(|| anyhow!("the action must be one of allow, warn, collapse, blur or hide"))
}

fn print_label(label: &Label, file: &Path, json: bool) -> Result<()> {
    let hash = label.target_hash.map(|hash| hex_encode(&hash));
    if json {
        let row = json!({
            "file": file.display().to_string(),
            "labeler": hex_encode(label.src()),
            "target": label.target_uri,
            "hash": hash,
            "value": label.val,
            "retract": label.neg,
            "reason": label.reason_cat,
            "created": label.cts,
            "expires": label.exp,
        });
        println!("{}", serde_json::to_string(&row)?);
    } else {
        println!("file={}", file.display());
        println!("labeler={}", hex_encode(label.src()));
        println!("target={}", label.target_uri);
        println!("hash={}", hash.as_deref().unwrap_or("-"));
        println!("value={}", label.val);
        println!("retract={}", label.neg);
        println!("reason={}", label.reason_cat.as_deref().unwrap_or("-"));
        println!("created={}", label.cts);
        println!(
            "expires={}",
            label
                .exp
                .map_or_else(|| "-".to_owned(), |exp| exp.to_string())
        );
    }
    Ok(())
}

fn print_resolution(
    target: &str,
    resolution: &Resolution,
    rejected: &[(String, String)],
    json: bool,
) -> Result<()> {
    if json {
        let because: Vec<_> = resolution
            .because
            .iter()
            .map(|(labeler, val)| json!({ "labeler": hex_encode(labeler), "value": val }))
            .collect();
        let rejected: Vec<_> = rejected
            .iter()
            .map(|(file, error)| json!({ "file": file, "error": error }))
            .collect();
        let row = json!({
            "target": target,
            "action": resolution.action.as_str(),
            "because": because,
            "rejected": rejected,
        });
        println!("{}", serde_json::to_string(&row)?);
    } else {
        println!("target={target} action={}", resolution.action.as_str());
        for (labeler, val) in &resolution.because {
            println!("because labeler={} value={val}", hex_encode(labeler));
        }
        for (file, error) in rejected {
            println!("rejected file={file} error={error}");
        }
    }
    Ok(())
}

/// Reads a raw 32-byte key file, the format `id` writes for its own keys.
fn read_key_file(path: &Path) -> Result<SigningKey> {
    let bytes = Zeroizing::new(
        std::fs::read(path)
            .with_context(|| format!("could not read key file {}", path.display()))?,
    );
    let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice()) else {
        bail!("{} is not a 32-byte key file", path.display());
    };
    Ok(SigningKey::from_bytes(&bytes))
}

fn parse_hex32(text: &str) -> Result<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("expected 64 hex characters");
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)?;
    }
    Ok(out)
}

fn unix_now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("the system clock is before 1970")?
        .as_secs())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const TARGET: &str = "id://example/post/1";
    const NOW: u64 = 1_796_860_000;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn fields(val: &str) -> LabelFields {
        LabelFields {
            target_uri: TARGET.to_owned(),
            target_hash: None,
            val: val.to_owned(),
            neg: false,
            reason_cat: None,
            cts: NOW - 60,
            exp: None,
        }
    }

    fn subscriptions_json(labeler: &SigningKey, mapping: &Value) -> Value {
        json!({
            "clock_skew_secs": 300,
            "labelers": { hex_encode(&labeler.verifying_key().to_bytes()): mapping },
        })
    }

    #[test]
    fn signed_label_file_round_trips_and_is_not_replaced() {
        let dir = TempDir::new().unwrap();
        let out = dir.path().join("spam.label");
        let labeler = key(7);
        let signed = sign(&labeler, fields("spam"), &out).unwrap();
        assert_eq!(read_label(&out).unwrap(), signed);
        let before = std::fs::read(&out).unwrap();
        assert!(sign(&labeler, fields("nsfw"), &out).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), before);
    }

    #[test]
    fn tampered_label_file_does_not_verify() {
        let dir = TempDir::new().unwrap();
        let out = dir.path().join("spam.label");
        sign(&key(7), fields("spam"), &out).unwrap();
        let mut bytes = std::fs::read(&out).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(&out, bytes).unwrap();
        assert!(read_label(&out).is_err());
    }

    #[test]
    fn subscriptions_parse_and_resolve_the_most_severe_action() {
        let dir = TempDir::new().unwrap();
        let labeler = key(7);
        let spam = dir.path().join("spam.label");
        let nsfw = dir.path().join("nsfw.label");
        sign(&labeler, fields("spam"), &spam).unwrap();
        sign(&labeler, fields("nsfw"), &nsfw).unwrap();
        let subscriptions = parse_subscriptions(&subscriptions_json(
            &labeler,
            &json!({"spam": "hide", "nsfw": "blur"}),
        ))
        .unwrap();
        let labels = vec![read_label(&spam).unwrap(), read_label(&nsfw).unwrap()];
        let resolution = subscriptions.resolve(TARGET, None, &labels, NOW);
        assert_eq!(resolution.action, LabelAction::Hide);
        assert_eq!(
            resolution.because,
            vec![(labeler.verifying_key().to_bytes(), "spam".to_owned())]
        );
        print_resolution(TARGET, &resolution, &[], false).unwrap();
        print_resolution(TARGET, &resolution, &[], true).unwrap();
    }

    #[test]
    fn malformed_subscriptions_are_refused() {
        let labeler = key(7);
        assert!(parse_subscriptions(&json!([])).is_err());
        assert!(parse_subscriptions(&json!({"other": 1})).is_err());
        assert!(parse_subscriptions(&json!({"clock_skew_secs": -1})).is_err());
        assert!(parse_subscriptions(&json!({"labelers": {"zz": {}}})).is_err());
        assert!(
            parse_subscriptions(&subscriptions_json(&labeler, &json!({"spam": "delete"}))).is_err()
        );
        assert!(
            parse_subscriptions(&subscriptions_json(&labeler, &json!({"Spam": "hide"}))).is_err()
        );
        let followed = parse_subscriptions(&subscriptions_json(&labeler, &json!({}))).unwrap();
        assert!(followed.follows(&labeler.verifying_key().to_bytes()));
    }

    #[test]
    fn hex32_needs_exactly_64_hex_characters() {
        assert_eq!(parse_hex32(&"ab".repeat(32)).unwrap(), [0xab; 32]);
        assert!(parse_hex32(&"ab".repeat(31)).is_err());
        assert!(parse_hex32(&"zz".repeat(32)).is_err());
    }

    #[test]
    fn key_file_must_be_32_bytes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("short.key");
        std::fs::write(&path, [1u8; 31]).unwrap();
        assert!(read_key_file(&path).is_err());
        std::fs::write(&path, [1u8; 32]).unwrap();
        assert_eq!(
            read_key_file(&path).unwrap().verifying_key(),
            key(1).verifying_key()
        );
    }
}
