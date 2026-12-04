//! The [`BoardObject`] kind, board-reference and shape-validation
//! impl, split out of `boards.rs` for the F11.10 module-size guard
//! (#1411, #16632). Behaviour is unchanged: this is the same impl
//! block, moved verbatim.

use super::*;

impl BoardObject {
    pub(super) fn kind_name(&self) -> &'static str {
        match self {
            Self::Board(_) => "board",
            Self::Rules(_) => "rules",
            Self::Forum(_) => "forum",
            Self::Thread(_) => "thread",
            Self::Post(_) => "post",
            Self::Attachment(_) => "attachment",
            Self::Membership(_) => "membership",
            Self::RoleAttestation(_) => "role_attestation",
            Self::ModerationAction(_) => "moderation_action",
            Self::BoardFork(_) => "board_fork",
            Self::Supersede(_) => "supersede",
            Self::Tombstone(_) => "tombstone",
            Self::Theme(_) => "theme",
            Self::GamePost(_) => "game_post",
            Self::GameChallengeAcceptance(_) => "game_challenge_acceptance",
            Self::GameTurn(_) => "game_turn",
            Self::GameSavePoint(_) => "game_save_point",
            Self::GameHandoff(_) => "game_handoff",
            Self::GameHandoffAcceptance(_) => "game_handoff_acceptance",
            Self::GameFork(_) => "game_fork",
            Self::BoardListing(_) => "board_listing",
        }
    }

    pub(super) fn board_ref(&self) -> Option<&ArtifactHash> {
        match self {
            Self::Board(_) | Self::BoardFork(_) | Self::Theme(_) => None,
            Self::Rules(value) => Some(&value.board),
            Self::Forum(value) => Some(&value.board),
            Self::Thread(value) => Some(&value.board),
            Self::Post(value) => Some(&value.board),
            Self::Attachment(value) => Some(&value.board),
            Self::Membership(value) => Some(&value.board),
            Self::RoleAttestation(value) => Some(&value.board),
            Self::ModerationAction(value) => Some(&value.board),
            Self::Supersede(value) => Some(&value.board),
            Self::Tombstone(value) => Some(&value.board),
            Self::BoardListing(value) => Some(&value.board),
            Self::GamePost(value) => Some(&value.board),
            Self::GameChallengeAcceptance(value) => Some(&value.board),
            Self::GameTurn(value) => Some(&value.board),
            Self::GameSavePoint(value) => Some(&value.board),
            Self::GameHandoff(value) => Some(&value.board),
            Self::GameHandoffAcceptance(value) => Some(&value.board),
            Self::GameFork(value) => Some(&value.board),
        }
    }

    pub(super) fn validate_shape(&self) -> Result<()> {
        match self {
            Self::Board(value) => validate_board_id(&value.board_id)?,
            Self::Rules(value) => {
                ensure!(value.revision > 0, "rules revision numbers start at 1");
                validate_text("rules text", &value.text, false)?;
            }
            Self::Forum(value) => validate_text("forum name", &value.name, false)?,
            Self::Thread(value) => validate_text("thread title", &value.title, false)?,
            Self::Post(value) => {
                validate_text("post body", &value.body, true)?;
                ensure!(
                    value.attachments.len() <= MAX_BOARD_REFERENCES,
                    "a post names at most {MAX_BOARD_REFERENCES} attachments"
                );
                let unique: BTreeSet<_> = value.attachments.iter().collect();
                ensure!(
                    unique.len() == value.attachments.len(),
                    "duplicate attachment reference"
                );
                if let Some(note_ref) = &value.note_ref {
                    validate_text("note home server", &note_ref.home_server, false)?;
                    ensure!(
                        is_public_key(&note_ref.sharer),
                        "note sharer is not canonical Ed25519 hex"
                    );
                }
                if let Some(passage) = value
                    .note_anchor
                    .as_ref()
                    .and_then(|anchor| anchor.passage.as_ref())
                {
                    validate_text("note passage section", &passage.section_id, false)?;
                }
            }
            Self::Attachment(value) => {
                validate_text("attachment media type", &value.media_type, false)?;
                ensure!(
                    value.media_type.len() <= 128,
                    "media type is at most 128 bytes"
                );
            }
            Self::Membership(value) => {
                ensure!(
                    is_public_key(&value.member),
                    "membership key is not canonical Ed25519 hex"
                );
                if let Some(name) = &value.display_name {
                    validate_text("display name", name, false)?;
                }
            }
            Self::RoleAttestation(value) => {
                ensure!(
                    is_public_key(&value.member),
                    "role subject is not canonical Ed25519 hex"
                );
            }
            Self::ModerationAction(value) => {
                if let Some(reason) = &value.reason {
                    validate_text("moderation reason", reason, true)?;
                }
            }
            Self::BoardFork(value) => {
                ensure!(
                    value.source_frontier.len() <= MAX_BOARD_REFERENCES,
                    "a fork cites at most {MAX_BOARD_REFERENCES} source objects"
                );
                let unique: BTreeSet<_> = value.source_frontier.iter().collect();
                ensure!(
                    unique.len() == value.source_frontier.len(),
                    "duplicate source frontier reference"
                );
            }
            Self::Theme(value) => {
                validate_text("theme name", &value.name, false)?;
                ensure!(
                    value.tokens.len() <= MAX_THEME_TOKENS,
                    "a theme names at most {MAX_THEME_TOKENS} tokens"
                );
                for (name, token) in &value.tokens {
                    validate_token_name(name)?;
                    ensure!(
                        !token.is_empty()
                            && token.len() <= MAX_THEME_TOKEN_VALUE_BYTES
                            && !token.contains('\0'),
                        "theme token value must be 1 to {MAX_THEME_TOKEN_VALUE_BYTES} bytes without NUL"
                    );
                }
                ensure!(
                    value.assets.len() <= MAX_BOARD_REFERENCES,
                    "a theme names at most {MAX_BOARD_REFERENCES} assets"
                );
                let unique: BTreeSet<_> = value.assets.iter().collect();
                ensure!(
                    unique.len() == value.assets.len(),
                    "duplicate theme asset reference"
                );
            }
            Self::GamePost(value) => {
                validate_text("game package version", &value.package.version, false)?;
                ensure!(
                    value.package.version.len() <= 128,
                    "game package version is at most 128 bytes"
                );
                validate_game_participants("game post", &value.participants)?;
                validate_game_data("game configuration", &value.configuration)?;
                validate_game_data("game genesis state", &value.genesis)?;
            }
            Self::GameChallengeAcceptance(_) => {}
            Self::GameSavePoint(value) => {
                validate_text("game package version", &value.package.version, false)?;
                ensure!(
                    value.package.version.len() <= 128,
                    "game package version is at most 128 bytes"
                );
            }
            Self::GameHandoff(value) => {
                ensure!(
                    is_public_key(&value.recipient),
                    "game handoff recipient is not a canonical Ed25519 key"
                );
                validate_game_data("game handoff terms", &value.terms)?;
            }
            Self::GameHandoffAcceptance(_) => {}
            Self::GameFork(value) => {
                validate_game_participants("game fork", &value.participants)?;
            }
            Self::GameTurn(value) => {
                validate_game_role(&value.role)?;
                validate_game_data("game turn action", &value.action)?;
            }
            Self::BoardListing(value) => {
                ensure!(
                    is_public_key(&value.host),
                    "listing host is not canonical Ed25519 hex"
                );
                ensure!(value.version > 0, "listing version numbers start at 1");
                if let Some(contact) = &value.contact {
                    validate_text("listing contact", contact, false)?;
                }
            }
            Self::Supersede(value) => ensure!(
                value.previous != value.replacement,
                "an object cannot supersede itself"
            ),
            Self::Tombstone(value) => {
                if let Some(reason) = &value.reason {
                    validate_text("tombstone reason", reason, true)?;
                }
            }
        }
        Ok(())
    }
}
