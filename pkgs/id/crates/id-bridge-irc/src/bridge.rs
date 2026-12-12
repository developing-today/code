//! The irc reference bridge (#18845 slice 3, IDEA-0487 and IDEA-0489;
//! source chapter `pkgs/id/book/research/research-apps.md`, "Bridges").
//!
//! A bridge carries ID content to and from an external system as a peer,
//! not a viewer. This module is that bridge's decision core for IRC:
//!
//! - **Declared source set.** The app states, in its `[bridge]` table
//!   ([`BridgeDeclaration`]), the channels it reads from and posts to,
//!   the creation grant it needs (one namespace, the kinds
//!   [`MESSAGE_KIND`] and [`REPLY_KIND`], a quota) and how long an
//!   imported message's capture is kept. A line from any other channel is
//!   ignored, and a post to any other channel is refused.
//! - **Identity mapping as operator configuration.** Which IRC network
//!   the bridge joins, which nick speaks for the app, and which IRC nicks
//!   map to which ID principals are the operator's, in an
//!   [`OperatorConfig`] kept outside the app. The app names none of them.
//!   An unmapped speaker is attributed as an external account, never as
//!   an ID principal.
//! - **Import as graph objects.** Each channel message becomes one object
//!   of kind [`MESSAGE_KIND`], authorized under an
//!   [`id_caps::creation_cap`] grant. Its [`Provenance`] names a
//!   [`SourceEvent::Bridge`] with the network and the message id (the
//!   `IRCv3` `msgid` tag, or a derived id), and its
//!   [`Provenance::digest`] is the citation others cite it by. A message
//!   that replies (`IRCv3` `+draft/reply` or `+reply`) to a message the
//!   bridge already knows, one it posted or one it imported, also gets a
//!   link of kind [`REPLY_KIND`] to that message's citation.
//! - **Visible quota.** A refused creation comes back with its
//!   [`CreationDenial`]; when the quota is spent that carries the
//!   [`QuotaExhausted`] event, which the ledger also keeps for the host
//!   to journal. Nothing is dropped silently.
//!
//! The module decides and records. It opens no connection and writes no
//! store: the host reads lines from the network the operator configured,
//! calls [`Bridge::import`], persists what comes back, sends what
//! [`Bridge::post`] returns, and reports the sent message's id back with
//! [`Bridge::record_posted`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fmt::Write as _;

use id_caps::creation_cap::{
    CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger, CreationRequest,
    CreationRights, Namespace, ObjectKind, Provenance, QuotaExhausted, SourceEvent,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::line::{self, Channel, Line, LineError, NameError, Nick};

/// The holder a bridge grant is issued to: the app's id.
pub const BRIDGE_HOLDER: &str = "irc";

/// The object kind of an imported channel message.
pub const MESSAGE_KIND: &str = "irc-message";

/// The link kind from an imported reply to the message it answers.
pub const REPLY_KIND: &str = "irc-reply";

/// Longest imported message text, in bytes.
pub const MAX_IMPORT_TEXT_BYTES: usize = 4096;

/// Longest posted text, in bytes. A server relays a message with the
/// sender's prefix added, so the text keeps well under the 512-byte line.
pub const MAX_POST_TEXT_BYTES: usize = 400;

/// Longest message id accepted from an `IRCv3` `msgid` tag, in bytes.
pub const MAX_MESSAGE_ID_BYTES: usize = 128;

/// Most message ids the bridge remembers for reply linking; the oldest
/// is forgotten first.
pub const MAX_KNOWN_MESSAGES: usize = 4096;

/// The `[bridge]` table of an app's `app.toml`: the source set, the
/// creation grant the app declares it needs, and the capture lifetime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDeclaration {
    /// The one namespace imported objects land in.
    pub namespace: Namespace,
    /// The kinds the bridge creates.
    pub kinds: BTreeSet<ObjectKind>,
    /// Whether the bridge creates objects, links, or both.
    pub rights: CreationRights,
    /// Most creations the app asks for under one grant.
    pub quota: u64,
    /// The declared source set: the channels read from and posted to.
    pub channels: BTreeSet<Channel>,
    /// How long an imported message's capture is kept, in seconds.
    pub capture_ttl_seconds: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeclaration {
    namespace: String,
    kinds: Vec<String>,
    quota: u64,
    channels: Vec<String>,
    capture_ttl_seconds: u64,
}

#[derive(Deserialize)]
struct RawAppToml {
    bridge: Option<RawDeclaration>,
}

/// Why a `[bridge]` declaration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclarationError {
    /// The `app.toml` did not parse, or its `[bridge]` table has an
    /// unknown, missing or mistyped field.
    Toml(String),
    /// The namespace or a kind is not a valid name.
    Name(id_caps::creation_cap::NameError),
    /// The table names no kind.
    NoKinds,
    /// The table names a kind the bridge does not create.
    UnknownKind(String),
    /// The quota is zero, so the bridge could import nothing.
    ZeroQuota,
    /// The table names no channel, so the source set is empty.
    NoChannels,
    /// A channel is not a valid channel name.
    Channel(NameError),
    /// The capture lifetime is zero.
    ZeroTtl,
}

impl fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(err) => write!(f, "app.toml [bridge] did not parse: {err}"),
            Self::Name(err) => write!(f, "app.toml [bridge] names an invalid name: {err}"),
            Self::NoKinds => f.write_str("app.toml [bridge] names no kind"),
            Self::UnknownKind(kind) => write!(
                f,
                "app.toml [bridge] names kind {kind}, which the bridge does not create"
            ),
            Self::ZeroQuota => f.write_str("app.toml [bridge] declares a zero quota"),
            Self::NoChannels => f.write_str("app.toml [bridge] declares no channel"),
            Self::Channel(err) => write!(f, "app.toml [bridge]: {err}"),
            Self::ZeroTtl => f.write_str("app.toml [bridge] declares a zero capture lifetime"),
        }
    }
}

impl std::error::Error for DeclarationError {}

impl BridgeDeclaration {
    /// The `[bridge]` declaration of an `app.toml`, or `None` when the
    /// app declares none (it is then a plain chat app and bridges
    /// nothing).
    ///
    /// # Errors
    ///
    /// [`DeclarationError`] when the file does not parse, or the table
    /// names an invalid or unknown kind, no kind, a zero quota, no or an
    /// invalid channel, or a zero capture lifetime.
    pub fn from_app_toml(source: &str) -> Result<Option<Self>, DeclarationError> {
        let raw: RawAppToml =
            toml::from_str(source).map_err(|err| DeclarationError::Toml(err.to_string()))?;
        let Some(raw) = raw.bridge else {
            return Ok(None);
        };
        let namespace = Namespace::new(&raw.namespace).map_err(DeclarationError::Name)?;
        if raw.kinds.is_empty() {
            return Err(DeclarationError::NoKinds);
        }
        let mut kinds = BTreeSet::new();
        let mut rights = CreationRights::NONE;
        for name in &raw.kinds {
            let right = match name.as_str() {
                MESSAGE_KIND => CreationRights::OBJECTS,
                REPLY_KIND => CreationRights::LINKS,
                other => return Err(DeclarationError::UnknownKind(other.to_owned())),
            };
            rights = rights.union(right);
            kinds.insert(ObjectKind::new(name).map_err(DeclarationError::Name)?);
        }
        if raw.quota == 0 {
            return Err(DeclarationError::ZeroQuota);
        }
        if raw.channels.is_empty() {
            return Err(DeclarationError::NoChannels);
        }
        let channels = raw
            .channels
            .iter()
            .map(|name| Channel::new(name).map_err(DeclarationError::Channel))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if raw.capture_ttl_seconds == 0 {
            return Err(DeclarationError::ZeroTtl);
        }
        Ok(Some(Self {
            namespace,
            kinds,
            rights,
            quota: raw.quota,
            channels,
            capture_ttl_seconds: raw.capture_ttl_seconds,
        }))
    }

    /// The grant a host issues from this declaration, held by
    /// [`BRIDGE_HOLDER`].
    #[must_use]
    pub fn grant(&self, expires_at: u64, nonce: u64) -> CreationGrant {
        CreationGrant {
            holder: BRIDGE_HOLDER.to_owned(),
            namespace: self.namespace.clone(),
            kinds: self.kinds.clone(),
            rights: self.rights,
            quota: self.quota,
            expires_at,
            nonce,
        }
    }

    /// Whether `cap` stays inside this declaration: the bridge's holder,
    /// the declared namespace, no undeclared kind or right, and no larger
    /// quota. [`Bridge::import`] refuses any other cap.
    #[must_use]
    pub fn admits(&self, cap: &CreationCap) -> bool {
        cap.holder == BRIDGE_HOLDER
            && cap.namespace == self.namespace
            && cap.kinds.is_subset(&self.kinds)
            && self.rights.contains(cap.rights)
            && cap.quota <= self.quota
    }
}

/// The operator's configuration of one bridge deployment: the network,
/// the nick that speaks for the app, and the identity mapping. It lives
/// with the operator, never in the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorConfig {
    /// The external network's name, as provenance records it.
    pub network: String,
    /// The nick the bridge speaks as. Lines from it are the bridge's own
    /// echoes and are not imported.
    pub speaks_as: Nick,
    /// IRC nicks that speak for ID principals, by folded nick.
    pub identities: BTreeMap<Nick, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOperatorConfig {
    network: String,
    speaks_as: String,
    #[serde(default)]
    identities: BTreeMap<String, String>,
}

/// Why an operator configuration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperatorConfigError {
    /// The file did not parse, or has an unknown, missing or mistyped
    /// field.
    Toml(String),
    /// The network name is empty, longer than 64 bytes, or holds a
    /// character other than ASCII letters, digits, `.`, `_` and `-`.
    Network(String),
    /// A nick is not a valid nick.
    Nick(NameError),
    /// A mapped principal is empty.
    EmptyPrincipal(String),
    /// Two mapped nicks fold to the same nick.
    DuplicateNick(String),
}

impl fmt::Display for OperatorConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(err) => write!(f, "bridge operator config did not parse: {err}"),
            Self::Network(name) => write!(f, "bridge operator config: bad network name {name:?}"),
            Self::Nick(err) => write!(f, "bridge operator config: {err}"),
            Self::EmptyPrincipal(nick) => {
                write!(
                    f,
                    "bridge operator config maps nick {nick} to an empty principal"
                )
            }
            Self::DuplicateNick(nick) => {
                write!(f, "bridge operator config maps nick {nick} twice")
            }
        }
    }
}

impl std::error::Error for OperatorConfigError {}

impl OperatorConfig {
    /// Parse an operator configuration file:
    ///
    /// ```toml
    /// network = "example-net"
    /// speaks_as = "id-bridge"
    ///
    /// [identities]
    /// alice = "player:alice"
    /// ```
    ///
    /// # Errors
    ///
    /// [`OperatorConfigError`] when the file does not parse, or names a
    /// bad network, a bad nick, an empty principal, or one nick twice.
    pub fn from_toml(source: &str) -> Result<Self, OperatorConfigError> {
        let raw: RawOperatorConfig =
            toml::from_str(source).map_err(|err| OperatorConfigError::Toml(err.to_string()))?;
        let network_ok = (1..=64).contains(&raw.network.len())
            && raw
                .network
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch));
        if !network_ok {
            return Err(OperatorConfigError::Network(raw.network));
        }
        let speaks_as = Nick::new(&raw.speaks_as).map_err(OperatorConfigError::Nick)?;
        let mut identities = BTreeMap::new();
        for (nick, principal) in raw.identities {
            if principal.trim().is_empty() {
                return Err(OperatorConfigError::EmptyPrincipal(nick));
            }
            let folded = Nick::new(&nick).map_err(OperatorConfigError::Nick)?;
            if identities.insert(folded, principal).is_some() {
                return Err(OperatorConfigError::DuplicateNick(nick));
            }
        }
        Ok(Self {
            network: raw.network,
            speaks_as,
            identities,
        })
    }
}

/// Who wrote an imported message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    /// A nick the operator maps to an ID principal.
    Mapped {
        /// The ID principal the nick speaks for.
        principal: String,
        /// The nick as it appeared on the line.
        nick: String,
    },
    /// A nick with no mapping: an external account, named by network.
    External {
        /// The external network.
        network: String,
        /// The nick as it appeared on the line.
        nick: String,
    },
}

/// A channel message imported as a graph object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgedMessage {
    /// The channel it was said in.
    pub channel: Channel,
    /// Who said it.
    pub author: Author,
    /// The text, with a CTCP `ACTION` unwrapped.
    pub text: String,
    /// Whether the message was a CTCP `ACTION` (`/me`).
    pub action: bool,
    /// Whether the message came as a `NOTICE`.
    pub notice: bool,
    /// The message's id in the network: the `msgid` tag, or a derived id
    /// starting `derived:`.
    pub message_id: String,
    /// The provenance that travels with the object.
    pub provenance: Provenance,
    /// The object's citation: its provenance digest.
    pub citation: [u8; 32],
    /// Until when the capture is kept, unix seconds.
    pub retain_until: u64,
}

/// A reply link from an imported message to the message it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgedReply {
    /// The citation of the message replied to.
    pub target: [u8; 32],
    /// The provenance that travels with the link.
    pub provenance: Provenance,
    /// The link's citation: its provenance digest.
    pub citation: [u8; 32],
}

/// What became of a reply link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyOutcome {
    /// The link was created.
    Linked(BridgedReply),
    /// The link was refused; the message itself was still imported.
    Refused(CreationDenial),
}

/// Why a line was read but not imported. None of these draws quota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ignored {
    /// The command is not `PRIVMSG` or `NOTICE`.
    NotAMessage(String),
    /// The message has no target or no text.
    Malformed,
    /// The target is not a channel (a private message).
    NotAChannel,
    /// The channel is outside the declared source set.
    UndeclaredChannel(String),
    /// The line has no sender nick.
    NoSender,
    /// The sender is the bridge's own nick: an echo of a post.
    OwnEcho,
    /// A CTCP request other than `ACTION`.
    Ctcp,
    /// The text is empty.
    EmptyText,
}

/// The result of reading one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Import {
    /// The line was imported as an object, with its reply link, if any.
    Filed {
        /// The imported message, boxed to keep [`Import`] small.
        message: Box<BridgedMessage>,
        /// The reply link, when the message replies to a known message,
        /// boxed for the same reason.
        reply: Option<Box<ReplyOutcome>>,
    },
    /// The line was read and left alone.
    Ignored(Ignored),
}

/// Why a line could not be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The line did not parse.
    Line(LineError),
    /// The presented cap is wider than the declaration admits.
    CapOutsideDeclaration,
    /// The text is longer than [`MAX_IMPORT_TEXT_BYTES`].
    TextTooLong(usize),
    /// The creation was refused. A spent quota carries the visible
    /// [`QuotaExhausted`] event.
    Refused(CreationDenial),
}

impl ImportError {
    /// The quota-exhaustion event, when that is why the import failed.
    #[must_use]
    pub const fn quota_exhausted(&self) -> Option<&QuotaExhausted> {
        match self {
            Self::Refused(CreationDenial::QuotaExhausted(event)) => Some(event),
            _ => None,
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(err) => write!(f, "{err}"),
            Self::CapOutsideDeclaration => {
                f.write_str("creation cap is wider than the bridge declaration")
            }
            Self::TextTooLong(len) => write!(
                f,
                "message text is {len} bytes, over the {MAX_IMPORT_TEXT_BYTES}-byte limit"
            ),
            Self::Refused(denial) => write!(f, "{denial}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// A line the host sends to post ID content into a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboundLine {
    /// The channel it goes to.
    pub channel: Channel,
    /// The protocol line, without its CR LF.
    pub line: String,
    /// The citation of the ID object the post carries, for
    /// [`Bridge::record_posted`] once the network names the message.
    pub carries: [u8; 32],
    /// Whether the text was cut to [`MAX_POST_TEXT_BYTES`].
    pub truncated: bool,
}

/// Why a post was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostRefusal {
    /// The channel is outside the declared source set.
    UndeclaredChannel(Channel),
    /// The text is empty once line breaks are flattened.
    EmptyText,
    /// The text carries a NUL.
    NulByte,
}

impl fmt::Display for PostRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndeclaredChannel(channel) => {
                write!(
                    f,
                    "channel {channel} is outside the bridge's declared source set"
                )
            }
            Self::EmptyText => f.write_str("post text is empty"),
            Self::NulByte => f.write_str("post text carries a NUL byte"),
        }
    }
}

impl std::error::Error for PostRefusal {}

/// One bridge deployment: the app's declaration, the operator's
/// configuration, and the message ids it knows for reply linking.
#[derive(Debug, Clone)]
pub struct Bridge {
    declaration: BridgeDeclaration,
    operator: OperatorConfig,
    known: BTreeMap<String, [u8; 32]>,
    order: VecDeque<String>,
    /// Count of fallback ids derived so far; see `derived_id` for the
    /// fallback identity policy this feeds.
    derived_seq: u64,
}

impl Bridge {
    /// A bridge from the app's declaration and the operator's
    /// configuration, knowing no messages yet.
    #[must_use]
    pub const fn new(declaration: BridgeDeclaration, operator: OperatorConfig) -> Self {
        Self {
            declaration,
            operator,
            known: BTreeMap::new(),
            order: VecDeque::new(),
            derived_seq: 0,
        }
    }

    /// The app's declaration.
    #[must_use]
    pub const fn declaration(&self) -> &BridgeDeclaration {
        &self.declaration
    }

    /// The operator's configuration.
    #[must_use]
    pub const fn operator(&self) -> &OperatorConfig {
        &self.operator
    }

    /// The citation the bridge knows for a message id, posted or
    /// imported.
    #[must_use]
    pub fn citation_of(&self, message_id: &str) -> Option<[u8; 32]> {
        self.known.get(message_id).copied()
    }

    /// Remember that the network named a posted message `message_id`
    /// (from the echo of [`Bridge::post`]'s line), so replies to it link
    /// to the ID object it carried.
    pub fn record_posted(&mut self, message_id: &str, carries: [u8; 32]) {
        self.remember(message_id, carries);
    }

    fn remember(&mut self, message_id: &str, citation: [u8; 32]) {
        if self.known.insert(message_id.to_owned(), citation).is_none() {
            self.order.push_back(message_id.to_owned());
        }
        while self.order.len() > MAX_KNOWN_MESSAGES {
            if let Some(oldest) = self.order.pop_front() {
                self.known.remove(&oldest);
            }
        }
    }

    /// Read one line received at `received_at` (unix seconds). A channel
    /// message from the declared source set, not from the bridge's own
    /// nick, is imported as one [`MESSAGE_KIND`] object under `cap`, and
    /// a reply to a known message also gets a [`REPLY_KIND`] link. Any
    /// other line is [`Import::Ignored`] without drawing quota.
    ///
    /// # Errors
    ///
    /// [`ImportError`] when the line does not parse, the cap is wider
    /// than the declaration, the text is too long, or the message's
    /// creation is refused.
    pub fn import(
        &mut self,
        cap: &CreationCap,
        ledger: &mut CreationLedger,
        raw: &str,
        received_at: u64,
    ) -> Result<Import, ImportError> {
        let line = line::parse(raw).map_err(ImportError::Line)?;
        let (channel, text, action, notice) = match self.classify(&line) {
            Ok(parts) => parts,
            Err(ignored) => return Ok(Import::Ignored(ignored)),
        };
        if !self.declaration.admits(cap) {
            return Err(ImportError::CapOutsideDeclaration);
        }
        if text.len() > MAX_IMPORT_TEXT_BYTES {
            return Err(ImportError::TextTooLong(text.len()));
        }
        let nick = line.source_nick().unwrap_or_default().to_owned();
        let message_id = line
            .tags
            .get("msgid")
            .filter(|id| valid_message_id(id))
            .cloned()
            .unwrap_or_else(|| {
                self.derived_id(&channel, &nick, received_at, &text, action, notice)
            });
        let source = SourceEvent::Bridge {
            network: self.operator.network.clone(),
            message_id: message_id.clone(),
        };
        let provenance = ledger
            .authorize(
                cap,
                &request(
                    &self.declaration,
                    MESSAGE_KIND,
                    CreationAct::Object,
                    &source,
                )
                .map_err(ImportError::Refused)?,
                received_at,
            )
            .map_err(ImportError::Refused)?;
        let citation = provenance.digest();
        let author = Nick::new(&nick)
            .ok()
            .and_then(|folded| self.operator.identities.get(&folded).cloned())
            .map_or_else(
                || Author::External {
                    network: self.operator.network.clone(),
                    nick: nick.clone(),
                },
                |principal| Author::Mapped {
                    principal,
                    nick: nick.clone(),
                },
            );
        let reply_to = ["+draft/reply", "+reply"]
            .iter()
            .find_map(|tag| line.tags.get(*tag))
            .and_then(|id| self.citation_of(id));
        let reply = reply_to.map(|target| {
            Box::new(
                match request(&self.declaration, REPLY_KIND, CreationAct::Link, &source)
                    .and_then(|req| ledger.authorize(cap, &req, received_at))
                {
                    Ok(provenance) => ReplyOutcome::Linked(BridgedReply {
                        target,
                        citation: provenance.digest(),
                        provenance,
                    }),
                    Err(denial) => ReplyOutcome::Refused(denial),
                },
            )
        });
        self.remember(&message_id, citation);
        Ok(Import::Filed {
            message: Box::new(BridgedMessage {
                channel,
                author,
                text,
                action,
                notice,
                message_id,
                provenance,
                citation,
                retain_until: received_at.saturating_add(self.declaration.capture_ttl_seconds),
            }),
            reply,
        })
    }

    /// The channel, text, action flag and notice flag of a line the
    /// bridge imports, or why it is left alone.
    fn classify(&self, line: &Line) -> Result<(Channel, String, bool, bool), Ignored> {
        let notice = match line.command.as_str() {
            "PRIVMSG" => false,
            "NOTICE" => true,
            other => return Err(Ignored::NotAMessage(other.to_owned())),
        };
        let [target, text] = line.params.as_slice() else {
            return Err(Ignored::Malformed);
        };
        if !target.starts_with(['#', '&']) {
            return Err(Ignored::NotAChannel);
        }
        let channel = Channel::new(target).map_err(|_| Ignored::NotAChannel)?;
        if !self.declaration.channels.contains(&channel) {
            return Err(Ignored::UndeclaredChannel(target.clone()));
        }
        let nick = line.source_nick().ok_or(Ignored::NoSender)?;
        if Nick::new(nick).is_ok_and(|folded| folded == self.operator.speaks_as) {
            return Err(Ignored::OwnEcho);
        }
        let (text, action) = match text.strip_prefix('\u{1}') {
            None => (text.clone(), false),
            Some(ctcp) => {
                let inner = ctcp.strip_suffix('\u{1}').unwrap_or(ctcp);
                match inner.strip_prefix("ACTION") {
                    Some(rest) if rest.is_empty() || rest.starts_with(' ') => {
                        (rest.trim_start_matches(' ').to_owned(), true)
                    }
                    _ => return Err(Ignored::Ctcp),
                }
            }
        };
        if text.trim().is_empty() {
            return Err(Ignored::EmptyText);
        }
        Ok((channel, text, action, notice))
    }

    /// Fallback identity policy for messages the network did not tag
    /// with a valid `msgid` (v2, #22314). The derived id hashes the
    /// network, channel, folded nick, text, receive second, the
    /// semantic kind flags (`action`, `notice`) and a per-bridge
    /// sequence number. The kind flags keep an ordinary message, a
    /// CTCP ACTION and a NOTICE with the same words distinct; the
    /// sequence number keeps genuinely repeated identical messages in
    /// the same second distinct, so no accepted event overwrites an
    /// earlier event's id-to-citation association in `known`.
    ///
    /// Replay/reconnect behaviour: derived ids are a local fallback,
    /// not a network identity. Within one bridge they are issued in
    /// import order; a fresh bridge re-derives the same ids only if it
    /// re-imports the same untagged lines in the same order at the
    /// same seconds, so an exact replay reproduces its ids, while a
    /// reordered or retimed replay gets fresh ids and cannot be
    /// deduplicated against the originals. Only a valid server
    /// `msgid` gives a message a stable cross-session identity.
    fn derived_id(
        &mut self,
        channel: &Channel,
        nick: &str,
        received_at: u64,
        text: &str,
        action: bool,
        notice: bool,
    ) -> String {
        let seq = self.derived_seq;
        self.derived_seq = self.derived_seq.saturating_add(1);
        let mut hasher = Sha256::new();
        hasher.update(b"id-bridge-irc/derived-message-id/v2\0");
        for part in [
            self.operator.network.as_bytes(),
            channel.as_str().as_bytes(),
            line::fold(nick).as_bytes(),
            text.as_bytes(),
        ] {
            hasher.update((part.len() as u64).to_be_bytes());
            hasher.update(part);
        }
        hasher.update(received_at.to_be_bytes());
        hasher.update([u8::from(action), u8::from(notice)]);
        hasher.update(seq.to_be_bytes());
        let digest: [u8; 32] = hasher.finalize().into();
        let mut id = String::from("derived:");
        for byte in digest {
            let _ = write!(id, "{byte:02x}");
        }
        id
    }

    /// The line that posts `text`, which carries the ID object cited by
    /// `carries`, into `channel` as the operator's nick. Line breaks are
    /// flattened to single spaces and the text is cut to
    /// [`MAX_POST_TEXT_BYTES`] on a character boundary.
    ///
    /// # Errors
    ///
    /// [`PostRefusal`] when the channel is outside the declared source
    /// set, or the text is empty or carries a NUL.
    pub fn post(
        &self,
        channel: &Channel,
        text: &str,
        carries: [u8; 32],
    ) -> Result<OutboundLine, PostRefusal> {
        if !self.declaration.channels.contains(channel) {
            return Err(PostRefusal::UndeclaredChannel(channel.clone()));
        }
        if text.contains('\0') {
            return Err(PostRefusal::NulByte);
        }
        let flat = text
            .split(['\r', '\n'])
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let flat = flat.trim();
        if flat.is_empty() {
            return Err(PostRefusal::EmptyText);
        }
        let mut end = flat.len().min(MAX_POST_TEXT_BYTES);
        while !flat.is_char_boundary(end) {
            end -= 1;
        }
        let truncated = end < flat.len();
        let body = &flat[..end];
        // A body starting with ':' or holding spaces is safe only as the
        // trailing parameter, which this line always uses.
        Ok(OutboundLine {
            channel: channel.clone(),
            line: format!("PRIVMSG {channel} :{body}"),
            carries,
            truncated,
        })
    }
}

fn request(
    declaration: &BridgeDeclaration,
    kind: &str,
    act: CreationAct,
    source: &SourceEvent,
) -> Result<CreationRequest, CreationDenial> {
    // The kinds are this module's constants, which are valid names; a
    // failure here would refuse the act rather than panic.
    let kind = ObjectKind::new(kind).map_err(|_| CreationDenial::ActNotGranted(act))?;
    Ok(CreationRequest {
        namespace: declaration.namespace.clone(),
        kind,
        act,
        source: source.clone(),
    })
}

fn valid_message_id(id: &str) -> bool {
    (1..=MAX_MESSAGE_ID_BYTES).contains(&id.len())
        && id.bytes().all(|byte| byte.is_ascii_graphic())
        && !id.starts_with("derived:")
}
