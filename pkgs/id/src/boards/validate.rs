//! Free validation helpers for board objects, split out of
//! `boards.rs` for the F11.10 module-size guard (#1411, #16632).
//! Re-exported at the `boards` level (`pub use validate::*;`), so
//! existing `super::` call sites in the sibling submodules
//! (feed, subscription, discovery) resolve exactly as before.

use std::collections::BTreeSet;
use std::io::{self, Write};

use anyhow::{Result, bail, ensure};
use ed25519_dalek::VerifyingKey;
use sha2::{Digest, Sha256};

use super::{GameParticipant, MAX_BOARD_TEXT_BYTES, MAX_GAME_DATA_BYTES, MAX_GAME_PARTICIPANTS};

pub fn validate_board_id(value: &str) -> Result<()> {
    ensure!(
        (1..=128).contains(&value.len())
            && value.bytes().all(|byte| byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || b"-_.".contains(&byte)),
        "board ID must be 1-128 lower-case ASCII letters, digits, '-', '_' or '.'"
    );
    Ok(())
}

pub fn validate_text(name: &str, value: &str, allow_empty: bool) -> Result<()> {
    ensure!(
        (allow_empty || !value.is_empty()) && value.len() <= MAX_BOARD_TEXT_BYTES,
        "{name} must be {} to {MAX_BOARD_TEXT_BYTES} bytes",
        if allow_empty { "0" } else { "1" }
    );
    ensure!(!value.contains('\0'), "{name} must not contain NUL");
    Ok(())
}

struct SerializedSizeLimit {
    limit: usize,
    written: usize,
}

impl Write for SerializedSizeLimit {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let remaining = self.limit.saturating_sub(self.written);
        let written = buffer.len().min(remaining);
        self.written += written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Lower-case hex SHA-256 of `bytes`, the canonical package-hash form.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn validate_game_participants(name: &str, participants: &[GameParticipant]) -> Result<()> {
    ensure!(
        !participants.is_empty() && participants.len() <= MAX_GAME_PARTICIPANTS,
        "a {name} assigns 1 to {MAX_GAME_PARTICIPANTS} participants"
    );
    let mut participant_roles = BTreeSet::new();
    for participant in participants {
        ensure!(
            is_public_key(&participant.author),
            "game participant is not a canonical Ed25519 key"
        );
        validate_game_role(&participant.role)?;
        ensure!(
            participant_roles.insert((participant.author.as_str(), participant.role.as_str())),
            "duplicate game participant (author, role) assignment"
        );
    }
    Ok(())
}

pub fn validate_game_data(name: &str, value: &serde_json::Value) -> Result<()> {
    let mut writer = SerializedSizeLimit {
        limit: MAX_GAME_DATA_BYTES,
        written: 0,
    };
    match serde_json::to_writer(&mut writer, value) {
        Ok(()) => Ok(()),
        Err(_) if writer.written == MAX_GAME_DATA_BYTES => {
            bail!("{name} is at most {MAX_GAME_DATA_BYTES} serialized bytes")
        }
        Err(error) => Err(error.into()),
    }
}

pub fn validate_token_name(value: &str) -> Result<()> {
    validate_ascii_identifier("theme token name", value, 64)
}

pub fn validate_game_role(value: &str) -> Result<()> {
    validate_ascii_identifier("game role identifier", value, 64)
}

pub fn validate_ascii_identifier(name: &str, value: &str, max_bytes: usize) -> Result<()> {
    ensure!(
        (1..=max_bytes).contains(&value.len())
            && value.bytes().all(|byte| byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || b"-_.".contains(&byte)),
        "{name} must be 1-{max_bytes} lower-case ASCII letters, digits, '-', '_' or '.'"
    );
    Ok(())
}

pub fn is_public_key(value: &str) -> bool {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return false;
    }
    let mut bytes = [0_u8; 32];
    for (index, pair) in value.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let high = (pair[0] as char).to_digit(16);
        let low = (pair[1] as char).to_digit(16);
        let (Some(high), Some(low)) = (high, low) else {
            return false;
        };
        bytes[index] = ((high << 4) | low) as u8;
    }
    VerifyingKey::from_bytes(&bytes).is_ok()
}
