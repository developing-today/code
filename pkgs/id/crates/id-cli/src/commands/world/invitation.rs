//! Versioned, pasteable invitations for one named world and signed release.
//!
//! The invitation carries a bearer capability. Its textual form and QR
//! payload are the same `id://ticket/` URI; callers must print it only as
//! the explicit result of `id world invite --share`.

use std::fs::OpenOptions;
use std::io::Write;
use std::net::SocketAddr;
use std::path::Path;

use anyhow::{Context, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};

const PREFIX: &str = "id://ticket/";
const LEGACY_PREFIX: &str = "idworld:invite:v1:";
/// Release expectations carried by a ticket. These must still be
/// checked against the signed release on the connected stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketRelease {
    /// Program content hash.
    pub module_hash: String,
    /// Signed manifest identity.
    pub release_identity: String,
    /// Publisher public key.
    pub publisher: String,
}

/// Validated connection data, shared by the command-line and full-screen
/// clients. Deliberately omit Debug because the capability grants access.
#[allow(missing_debug_implementations)]
pub struct TicketTarget {
    /// Authenticated Iroh endpoint to dial.
    pub node: String,
    /// Exact named world to route each frame to.
    pub world: String,
    /// Bearer secret for this participant.
    pub capability: String,
    /// Direct connection hints, after applying explicit overrides.
    pub addrs: Vec<SocketAddr>,
    /// Untrusted release expectations to compare with the verified proof.
    pub release: TicketRelease,
}

impl TicketTarget {
    /// Maximum byte length of the canonical or legacy ticket text.
    pub const MAX_TEXT_BYTES: usize = 16 * 1024;

    /// Decode the same ticket the line-oriented client accepts.
    ///
    /// # Errors
    ///
    /// Returns a fixed message when a field or the encoding is invalid.
    pub fn decode(text: &str, addrs: &[SocketAddr]) -> Result<Self, &'static str> {
        validate_endpoint_hints(addrs)?;
        let invite = WorldInvitation::decode(text)?;
        let addrs = invite.connection_hints(addrs).to_vec();
        Ok(Self {
            node: invite.node,
            world: invite.world,
            capability: invite.capability,
            addrs,
            release: TicketRelease {
                module_hash: invite.module_hash,
                release_identity: invite.release_identity,
                publisher: invite.publisher,
            },
        })
    }
}

const MAX_TEXT_BYTES: usize = TicketTarget::MAX_TEXT_BYTES;
const MAX_CAPABILITY_BYTES: usize = 8 * 1024;
const MAX_ENDPOINT_HINTS: usize = 16;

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) endpoint_hints: Vec<SocketAddr>,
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
            endpoint_hints: Vec::new(),
        };
        invitation.validate()?;
        Ok(invitation)
    }

    pub(super) fn with_endpoint_hints(mut self, endpoint_hints: Vec<SocketAddr>) -> Self {
        self.endpoint_hints = endpoint_hints;
        self
    }

    pub(super) fn connection_hints<'a>(
        &'a self,
        explicit_hints: &'a [SocketAddr],
    ) -> &'a [SocketAddr] {
        if explicit_hints.is_empty() {
            &self.endpoint_hints
        } else {
            explicit_hints
        }
    }

    pub(super) fn encode(&self) -> Result<String, &'static str> {
        self.validate()?;
        let payload = serde_json::to_vec(self).map_err(|_| "could not encode invitation")?;
        let encoded = format!("{PREFIX}{}", BASE32_NOPAD.encode(&payload));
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
        let bytes = if let Some(payload) = text.strip_prefix(PREFIX) {
            // RFC 4648 uppercase, unpadded, with zero trailing bits. Do not
            // URL-decode or normalize: paste and QR carry the exact same URI.
            BASE32_NOPAD
                .decode(payload.as_bytes())
                .map_err(|_| "invalid invitation encoding")?
        } else if let Some(payload) = text.strip_prefix(LEGACY_PREFIX) {
            URL_SAFE_NO_PAD
                .decode(payload)
                .map_err(|_| "invalid invitation encoding")?
        } else {
            return Err("unrecognized invitation; expected an id ticket or legacy idworld invite");
        };
        let invitation: Self = id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
            .map_err(|_| "invalid invitation payload")?;
        invitation.validate()?;
        Ok(invitation)
    }

    fn validate(&self) -> Result<(), &'static str> {
        validate_endpoint_hints(&self.endpoint_hints)?;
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
        if self.capability.trim().is_empty()
            || self.capability.len() > MAX_CAPABILITY_BYTES
            || self.capability.chars().any(char::is_control)
        {
            return Err("invitation contains an invalid capability");
        }
        Ok(())
    }
}

pub(super) fn validate_endpoint_hints(endpoint_hints: &[SocketAddr]) -> Result<(), &'static str> {
    if endpoint_hints.len() > MAX_ENDPOINT_HINTS {
        return Err("an invitation can contain at most 16 endpoint address hints");
    }
    Ok(())
}

fn is_hex_id(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn write_qr_svg(path: &Path, invitation: &str) -> Result<()> {
    let svg = id_core::qr::svg(invitation).context("could not encode invitation as QR SVG")?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("could not create QR SVG at {}", path.display()))?;
    file.write_all(svg.as_bytes())
        .with_context(|| format!("could not write QR SVG at {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("could not finish QR SVG at {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    use super::WorldInvitation;

    /// Oracle: the actual share codec supplies all terminal fields, and
    /// an explicit target address replaces the ticket's transport hints.
    #[test]
    fn ticket_target_uses_the_share_codec_and_cli_address_precedence() {
        let direct = SocketAddr::from((Ipv4Addr::LOCALHOST, 4242));
        let explicit = SocketAddr::from((Ipv4Addr::LOCALHOST, 5151));
        let invite = invitation().with_endpoint_hints(vec![direct]);
        let uri = invite.encode().unwrap();
        let target = super::TicketTarget::decode(&uri, &[]).unwrap();
        assert_eq!(target.node, invite.node);
        assert_eq!(target.world, invite.world);
        assert_eq!(target.capability, invite.capability);
        assert_eq!(target.addrs, [direct]);
        assert_eq!(target.release.publisher, invite.publisher);
        assert_eq!(target.release.module_hash, invite.module_hash);
        assert_eq!(target.release.release_identity, invite.release_identity);
        let other = super::TicketTarget::decode(&uri, &[explicit]).unwrap();
        assert_eq!(other.addrs, [explicit]);
    }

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
        // Oracle: #22017's canonical ticket URI, identical in paste and QR.
        assert!(paste.starts_with("id://ticket/"));

        let svg = id_core::qr::svg(&paste).unwrap();
        assert_eq!(id_core::qr::decode_svg(&svg).unwrap(), paste);

        let decoded = WorldInvitation::decode(&paste).unwrap();
        assert_eq!(decoded.node, invitation.node);
        assert_eq!(decoded.world, "arena");
        assert_eq!(decoded.capability, invitation.capability);
        assert_eq!(decoded.module_hash, invitation.module_hash);
        assert_eq!(decoded.release_identity, invitation.release_identity);
        assert_eq!(decoded.publisher, invitation.publisher);
    }

    #[test]
    fn legacy_invites_still_decode() {
        // Oracle: the previous v1 encoder's exact base64url JSON envelope.
        let original = invitation();
        let legacy = format!(
            "idworld:invite:v1:{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&original).unwrap())
        );
        assert!(WorldInvitation::decode(&legacy).unwrap() == original);
    }

    #[test]
    fn ticket_roundtrip_preserves_explicit_endpoint_address_hints() {
        // Oracle: the v1 JSON envelope roundtrip preserves numeric socket
        // hints exactly, including IPv6 bracket notation.
        let mut value = serde_json::to_value(invitation()).unwrap();
        value["endpoint_hints"] = serde_json::json!(["127.0.0.1:17001", "[::1]:17002"]);
        let payload = data_encoding::BASE32_NOPAD.encode(&serde_json::to_vec(&value).unwrap());
        let decoded = WorldInvitation::decode(&format!("id://ticket/{payload}")).unwrap();
        let roundtrip = serde_json::to_value(decoded).unwrap();
        assert_eq!(
            roundtrip["endpoint_hints"],
            serde_json::json!(["127.0.0.1:17001", "[::1]:17002"])
        );
    }

    #[test]
    fn explicit_join_hints_override_the_ticket_hints() {
        // Oracle: user-supplied CLI hints keep precedence; absent CLI hints
        // fall back to the addresses the inviter explicitly placed in ticket.
        let ticket_hints = vec!["127.0.0.1:17001".parse().unwrap()];
        let invitation = invitation().with_endpoint_hints(ticket_hints.clone());
        assert_eq!(invitation.connection_hints(&[]), ticket_hints);

        let explicit = vec!["127.0.0.1:17002".parse().unwrap()];
        assert_eq!(invitation.connection_hints(&explicit), explicit);
    }

    #[test]
    fn invitation_refuses_more_than_sixteen_endpoint_hints() {
        // Oracle: the ticket's serialized address set is bounded before use.
        let address: SocketAddr = "127.0.0.1:17001".parse().unwrap();
        let too_many = vec![address; super::MAX_ENDPOINT_HINTS + 1];
        assert_eq!(
            super::validate_endpoint_hints(&too_many),
            Err("an invitation can contain at most 16 endpoint address hints")
        );
        assert!(invitation().with_endpoint_hints(too_many).encode().is_err());
    }

    proptest::proptest! {
        #[test]
        fn ticket_roundtrip_preserves_ipv4_endpoint_hints(
            octets in proptest::prelude::any::<[u8; 4]>(),
            port in 1u16..=u16::MAX,
        ) {
            // Oracle: the invitation serializer roundtrip preserves every
            // generated IPv4 socket address exactly.
            let address = SocketAddr::from((Ipv4Addr::from(octets), port));
            let original = invitation().with_endpoint_hints(vec![address]);
            let decoded = WorldInvitation::decode(&original.encode().unwrap()).unwrap();
            proptest::prop_assert_eq!(decoded.endpoint_hints, vec![address]);
        }
    }

    proptest::proptest! {
        #[test]
        fn ticket_roundtrip_preserves_valid_bearers(capability in "[^\\p{Cc}]{1,256}") {
            // Oracle: lossless envelope roundtrip and RFC 4648 canonical alphabet.
            let mut original = invitation();
            original.capability = capability;
            let text = original.encode().unwrap();
            let payload = text.strip_prefix("id://ticket/").unwrap();
            proptest::prop_assert!(payload.bytes().all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b)));
            let decoded = WorldInvitation::decode(&text).unwrap();
            proptest::prop_assert!(decoded == original);
            proptest::prop_assert_eq!(decoded.encode().unwrap(), text);
        }
    }

    #[test]
    fn ticket_refuses_malformed_encoding_and_invalid_envelopes() {
        // Oracle: strict RFC 4648 decoding followed by the existing v1 schema.
        for payload in [
            "",
            "MY======",
            "my",
            "MZ",
            "%4D%59",
            "MY?x=1",
            "MY#fragment",
        ] {
            assert!(WorldInvitation::decode(&format!("id://ticket/{payload}")).is_err());
        }
        let valid = invitation().encode().unwrap();
        let payload = valid.strip_prefix("id://ticket/").unwrap();
        for mutated in [payload.to_lowercase(), format!("{payload}=")] {
            assert!(WorldInvitation::decode(&format!("id://ticket/{mutated}")).is_err());
        }

        // Change only unused trailing bits of an otherwise valid envelope.
        let mut trailing = invitation();
        while serde_json::to_vec(&trailing).unwrap().len() % 5 == 0 {
            trailing.capability.push('x');
        }
        let mut text = trailing.encode().unwrap();
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let last = text.pop().unwrap() as u8;
        let index = alphabet.iter().position(|byte| *byte == last).unwrap();
        text.push(alphabet[index | 1] as char);
        assert!(WorldInvitation::decode(&text).is_err());

        let original = invitation();
        let json = serde_json::to_string(&original).unwrap();
        let duplicate = format!("{{\"version\":1,{}", json.strip_prefix('{').unwrap());
        let mut unsupported = original;
        unsupported.version = 2;
        for bytes in [
            duplicate.into_bytes(),
            serde_json::to_vec(&unsupported).unwrap(),
            b"not json".to_vec(),
        ] {
            let text = format!("id://ticket/{}", data_encoding::BASE32_NOPAD.encode(&bytes));
            assert!(WorldInvitation::decode(&text).is_err());
        }
    }

    #[test]
    fn qr_svg_writer_creates_a_private_file_without_overwriting() {
        let invitation = invitation().encode().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invitation.svg");

        super::write_qr_svg(&path, &invitation).unwrap();
        let svg = std::fs::read_to_string(&path).unwrap();
        assert_eq!(id_core::qr::decode_svg(&svg).unwrap(), invitation);
        assert!(super::write_qr_svg(&path, "replacement").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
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

    #[test]
    fn whitespace_capability_and_excess_override_hints_are_refused() {
        assert!(
            WorldInvitation::new(
                "11".repeat(32),
                "arena".to_owned(),
                "   ".to_owned(),
                "22".repeat(32),
                "33".repeat(32),
                "44".repeat(32),
            )
            .is_err()
        );

        let encoded = invitation().encode().unwrap();
        let too_many: Vec<SocketAddr> = (0..17)
            .map(|i| SocketAddr::from(([127, 0, 0, 1], 4000 + i)))
            .collect();
        assert!(super::TicketTarget::decode(&encoded, &too_many).is_err());
    }
}
