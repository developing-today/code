//! Versioned, pasteable invitations for one named world and signed release.
//!
//! The invitation carries a bearer capability. Its textual form and QR
//! payload are the same `idworld:` string; callers must print it only as
//! the explicit result of `id world invite --share`.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "idworld:invite:v1:";
const MAX_TEXT_BYTES: usize = 16 * 1024;
const MAX_CAPABILITY_BYTES: usize = 8 * 1024;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct WorldInvitation {
    version: u8,
    pub(super) node: String,
    pub(super) world: String,
    pub(super) capability: String,
    pub(super) module_hash: String,
    pub(super) release_identity: String,
    pub(super) publisher: String,
}

impl WorldInvitation {
    pub(super) fn new(
        node: String,
        world: String,
        capability: String,
        module_hash: String,
        release_identity: String,
        publisher: String,
    ) -> Result<Self, &'static str> {
        let invitation = Self {
            version: 1,
            node,
            world,
            capability,
            module_hash,
            release_identity,
            publisher,
        };
        invitation.validate()?;
        Ok(invitation)
    }

    pub(super) fn encode(&self) -> Result<String, &'static str> {
        self.validate()?;
        let payload = serde_json::to_vec(self).map_err(|_| "could not encode invitation")?;
        let encoded = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(payload));
        if encoded.len() > MAX_TEXT_BYTES {
            return Err("invitation is too large to paste or encode as QR");
        }
        Ok(encoded)
    }

    pub(super) fn decode(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        if text.len() > MAX_TEXT_BYTES {
            return Err("invitation is too large to paste or encode as QR");
        }
        let payload = text
            .strip_prefix(PREFIX)
            .ok_or("unrecognized invitation; expected an idworld invite")?;
        let bytes = URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| "invalid invitation encoding")?;
        let invitation: Self = id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
            .map_err(|_| "invalid invitation payload")?;
        invitation.validate()?;
        Ok(invitation)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 {
            return Err("unsupported invitation version");
        }
        if !is_hex_id(&self.node) || !is_hex_id(&self.module_hash) || !is_hex_id(&self.publisher) {
            return Err("invitation contains an invalid node, module, or publisher identity");
        }
        if !is_hex_id(&self.release_identity) {
            return Err("invitation contains an invalid signed release identity");
        }
        if id_worlds::world_hub::validate_world_name(&self.world).is_err() {
            return Err("invitation must name one valid world");
        }
        if self.capability.is_empty()
            || self.capability.len() > MAX_CAPABILITY_BYTES
            || self.capability.chars().any(char::is_control)
        {
            return Err("invitation contains an invalid capability");
        }
        Ok(())
    }
}

fn is_hex_id(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    use super::WorldInvitation;

    fn invitation() -> WorldInvitation {
        WorldInvitation::new(
            "11".repeat(32),
            "arena".to_owned(),
            "test-capability-not-a-secret".to_owned(),
            "22".repeat(32),
            "33".repeat(32),
            "44".repeat(32),
        )
        .unwrap()
    }

    #[test]
    fn paste_and_qr_use_the_same_exact_versioned_payload() {
        let invitation = invitation();
        let paste = invitation.encode().unwrap();
        let qr_payload = invitation.encode().unwrap();
        assert_eq!(paste, qr_payload);
        assert!(paste.starts_with("idworld:invite:v1:"));

        let decoded = WorldInvitation::decode(&paste).unwrap();
        assert_eq!(decoded.node, invitation.node);
        assert_eq!(decoded.world, "arena");
        assert_eq!(decoded.capability, invitation.capability);
        assert_eq!(decoded.module_hash, invitation.module_hash);
        assert_eq!(decoded.release_identity, invitation.release_identity);
        assert_eq!(decoded.publisher, invitation.publisher);
    }

    #[test]
    fn malformed_or_unbounded_invitations_are_refused_before_join() {
        assert!(WorldInvitation::decode("not-an-invitation").is_err());
        assert!(WorldInvitation::decode("idworld:invite:v1:not_base64!").is_err());
        assert!(WorldInvitation::decode(&"x".repeat(16 * 1024 + 1)).is_err());
        let duplicate_fields = format!(
            "idworld:invite:v1:{}",
            URL_SAFE_NO_PAD.encode(
                br#"{"version":1,"version":1,"node":"1111111111111111111111111111111111111111111111111111111111111111","world":"arena","capability":"dummy","module_hash":"2222222222222222222222222222222222222222222222222222222222222222","release_identity":"3333333333333333333333333333333333333333333333333333333333333333","publisher":"4444444444444444444444444444444444444444444444444444444444444444"}"#
            )
        );
        assert!(WorldInvitation::decode(&duplicate_fields).is_err());
        assert!(
            WorldInvitation::new(
                "not-a-node-id".to_owned(),
                "arena".to_owned(),
                "test-capability".to_owned(),
                "22".repeat(32),
                "33".repeat(32),
                "44".repeat(32),
            )
            .is_err()
        );
        assert!(
            WorldInvitation::new(
                "11".repeat(32),
                "".to_owned(),
                "test-capability".to_owned(),
                "22".repeat(32),
                "33".repeat(32),
                "44".repeat(32),
            )
            .is_err()
        );
    }
}
