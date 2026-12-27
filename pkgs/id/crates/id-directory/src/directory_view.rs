//! What a viewer may see of a server's directory, shaped once for every transport.
//!
//! HTTP serializes a [`DirectoryView`] as JSON and SSH renders it with
//! [`render_text`]. Visibility is decided here alone, so an entity shown on one
//! transport is shown on the other.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::directory::{
    Actor, Directory, DirectoryEntry, Envelope, EnvelopeKind, Level, Member, Received, Refusal,
    normalize_email, normalize_key,
};
use crate::directory_auth::{Caller, DirectoryAuth, Principal, Purpose, PurposeKind};
use crate::directory_mail::Mail;
use id_caps::world_scopes::WorldScopes;
use id_core::petname::{Contact, Label, Petnames, labels};
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope_net::EnvelopeBoundaryGate;
use id_sync::envelope_outbox::{Entry, Finish, Outbox, Payload, check_target};

/// Who is looking at the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Viewer {
    /// No proof: account names and public groups only.
    Anonymous,
    /// An account, by its ID.
    Account(String),
    /// The admin token: everything.
    Admin,
}

impl Viewer {
    /// The viewer a caller is. The admin token wins, then an account
    /// credential, then a session, then a signing key. A key no account holds
    /// reads as anonymous, since it may be about to sign up.
    ///
    /// # Errors
    ///
    /// Fails when a credential or session presented names no current account.
    pub fn resolve(
        directory: &Directory,
        auth: &mut DirectoryAuth,
        caller: &Caller,
        now: u64,
    ) -> Result<Self> {
        if caller.admin {
            return Ok(Self::Admin);
        }
        if let Some(credential) = &caller.credential {
            return directory
                .account_for(credential)
                .map(Self::Account)
                .ok_or_else(|| anyhow!(Refusal::Unauthenticated("unknown credential".to_owned())));
        }
        if let Some(token) = &caller.session {
            return match auth.principal(token, now) {
                Some(Principal::Admin) => Ok(Self::Admin),
                Some(Principal::Account(id)) if directory.account(&id).is_some() => {
                    Ok(Self::Account(id))
                }
                _ => Err(anyhow!(Refusal::Unauthenticated(
                    "session has ended; sign in again".to_owned()
                ))),
            };
        }
        if let Some(key) = &caller.key {
            return Ok(directory
                .account_for_key(key)
                .map_or(Self::Anonymous, Self::Account));
        }
        Ok(Self::Anonymous)
    }
}

/// What one viewer may see of the directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryView {
    /// `admin`, `anonymous`, or the viewer's account ID.
    pub viewer: String,
    /// Every account's ID and name. Details appear only for the account itself and the admin.
    pub accounts: Vec<AccountView>,
    /// Public groups, every group the viewer belongs to, and every group for the admin.
    pub groups: Vec<GroupView>,
    /// The viewer's own envelopes still in, or recently left, the outbox.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliveries: Vec<DeliveryView>,
    /// Events waiting on missing dependencies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<WaitingView>,
    /// Events voided in causal order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voided: Vec<VoidedView>,
    /// Chains frozen due to forks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<FrozenView>,
}

/// An account as one viewer sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountView {
    /// The account ID.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The viewer's private petname for the account; shown only to the account itself.
    pub petname: Option<String>,
    /// Whether the account is verified, by an admin or a confirmed email; shown to the account and the admin.
    pub verified: Option<bool>,
    /// Public keys the account signs in with, besides its own ID; shown to the account and the admin.
    pub keys: Option<Vec<String>>,
    /// Confirmed email addresses; shown to the account and the admin.
    pub emails: Option<Vec<String>>,
    /// The permissions the account holds; shown to the account and the admin.
    pub scopes: Option<Vec<String>>,
    /// The account's friends; shown to the account and the admin.
    pub friends: Option<Vec<String>>,
    /// Friend requests received; shown to the account and the admin.
    pub incoming: Option<Vec<String>>,
    /// Friend requests sent; shown to the account and the admin.
    pub outgoing: Option<Vec<String>>,
}

/// A group as one viewer sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupView {
    /// The group ID.
    pub id: u64,
    /// The group name.
    pub name: String,
    /// The group description.
    pub description: String,
    /// Whether anonymous viewers may see the group.
    pub public: bool,
    /// The permissions members gain from the group.
    pub scopes: Vec<String>,
    /// The viewer's own level in the group.
    pub level: Option<Level>,
    /// Direct members with their levels; shown at `read` or better, and to the admin.
    pub members: Option<Vec<MemberView>>,
}

/// A direct member of a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberView {
    /// The member: an account or a nested group.
    pub member: Member,
    /// The member's name.
    pub name: String,
    /// The member's level in the group.
    pub level: Level,
}

/// A request against the directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum DirectoryAction {
    /// Read what the viewer may see.
    View,
    /// Create an account with a credential, returned once.
    SignUp {
        /// The display name.
        name: String,
    },
    /// Create an account identified by the key the request was signed with, with no email.
    SignUpKey {
        /// The display name.
        name: String,
    },
    /// Turn the viewer's account or admin proof into a session token.
    OpenSession,
    /// End the session the request presented.
    SignOut,
    /// Add a key to the viewer's account. The request must be signed with that key.
    AddKey {
        /// The public key, as hex.
        key: String,
    },
    /// Remove a key the viewer's account added. Its own ID stays.
    RemoveKey {
        /// The public key, as hex.
        key: String,
    },
    /// Mail a confirmation code for an address to the viewer's account.
    AddEmail {
        /// The address.
        address: String,
    },
    /// Confirm an address with the code mailed for it.
    ConfirmEmail {
        /// The address.
        address: String,
        /// The six-digit code.
        code: String,
    },
    /// Remove an address from the viewer's account.
    RemoveEmail {
        /// The address.
        address: String,
    },
    /// Mail a sign-in code if the address belongs to an account. The answer is the same either way.
    SignInEmail {
        /// The address.
        address: String,
    },
    /// Trade a sign-in code for a session.
    ConfirmSignIn {
        /// The address.
        address: String,
        /// The six-digit code.
        code: String,
    },
    /// Give an account a petname only the viewer sees, replacing any it had.
    SetPetname {
        /// The account, by its ID.
        account: String,
        /// The petname.
        name: String,
    },
    /// Change a petname the viewer already gave an account.
    RenamePetname {
        /// The account, by its ID.
        account: String,
        /// The new petname.
        name: String,
    },
    /// Forget the petname the viewer gave an account.
    RemovePetname {
        /// The account, by its ID.
        account: String,
    },
    /// Create a group the viewer founds.
    CreateGroup {
        /// The group name.
        name: String,
        /// The group description.
        description: String,
        /// Permission names the group grants.
        scopes: Vec<String>,
    },
    /// Rename a group, redescribe it, or change its permissions.
    UpdateGroup {
        /// The group ID.
        group: u64,
        /// The group name.
        name: String,
        /// The group description.
        description: String,
        /// Permission names the group grants.
        scopes: Vec<String>,
    },
    /// Show a group to anonymous viewers, or hide it again.
    SetPublic {
        /// The group ID.
        group: u64,
        /// Whether anonymous viewers may see the group.
        public: bool,
    },
    /// Delete a group.
    DeleteGroup {
        /// The group ID.
        group: u64,
    },
    /// Add a member to a group at a level, or remove it with no level.
    SetMember {
        /// The group ID.
        group: u64,
        /// The account or nested group.
        member: Member,
        /// The level to hold, or none to remove.
        level: Option<Level>,
    },
    /// Ask an account to be friends. A remote account is signed for with the
    /// viewer's credential and queued for its server.
    RequestFriend {
        /// The account asked.
        to: String,
        /// Where the account lives, if it is on another server.
        remote: Option<RemoteFriend>,
    },
    /// Accept a friend request. A remote requester is answered through its
    /// server, signed with the viewer's credential.
    AcceptFriend {
        /// The account that asked.
        from: String,
        /// Where the requester lives, if it is on another server.
        remote: Option<RemoteFriend>,
    },
    /// Remove a friend, or withdraw a request.
    RemoveFriend {
        /// The other account.
        other: String,
    },
    /// Apply a friend envelope another server signed, for a local account.
    Receive {
        /// The envelope.
        envelope: Envelope,
    },
    /// Store a signed artifact another server holds, and apply what it says.
    ReceiveArtifact {
        /// The artifact.
        artifact: SignedArtifact,
    },
    /// Read an account's signed artifacts after a sequence number.
    ReadArtifacts {
        /// The account.
        account: String,
        /// Only artifacts with a sequence number after this one.
        after: u64,
    },
    /// Publish structured JSON as a signed document of the signed-in account.
    PublishDocument {
        /// What the content is, such as `application/json`.
        media_type: String,
        /// The content itself.
        content: serde_json::Value,
        /// Hashes of artifacts the account had applied before this one.
        after: Vec<String>,
    },
    /// Label an artifact, by its hash, as the signed-in account.
    PublishTag {
        /// The hash of the artifact labelled.
        subject: String,
        /// The label, such as `author`.
        name: String,
        /// The label's value, such as an account key.
        value: Option<String>,
        /// Hashes of artifacts the account had applied before this one.
        after: Vec<String>,
    },
    /// Verify an account. Admin only.
    Verify {
        /// The account ID.
        account: String,
    },
}

/// Where an account on another server is reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFriend {
    /// The other server: an endpoint ticket, which carries addresses, or a bare
    /// node ID, which needs discovery. Envelopes and artifacts go to it over iroh.
    pub node: String,
    /// The other server's world ID, which the envelope is addressed to.
    pub audience: String,
}

impl DirectoryAction {
    /// Whether the action sends mail, and so needs a mail sink configured.
    #[must_use]
    pub const fn sends_mail(&self) -> bool {
        matches!(self, Self::AddEmail { .. } | Self::SignInEmail { .. })
    }

    /// Whether the action may queue envelopes or artifacts for other servers.
    /// Whether it does depends on the directory: see [`Self::queues_for_other_servers`].
    #[must_use]
    pub const fn sends_envelope(&self) -> bool {
        matches!(
            self,
            Self::RequestFriend {
                remote: Some(_),
                ..
            } | Self::AcceptFriend {
                remote: Some(_),
                ..
            } | Self::RemoveFriend { .. }
                | Self::PublishDocument { .. }
                | Self::PublishTag { .. }
        )
    }

    /// Whether the action queues something for another server, judged from the
    /// directory as it is now. Only such an action needs an outbox. A removal or
    /// a publish that no home server is declared for queues nothing, so it works
    /// on a server without one.
    #[must_use]
    pub fn queues_for_other_servers(
        &self,
        directory: &Directory,
        auth: &mut DirectoryAuth,
        caller: &Caller,
        now: u64,
    ) -> bool {
        let signed = caller.credential.is_some();
        let declared = |account: &str| {
            directory
                .artifacts()
                .declared(account)
                .is_some_and(|declared| !declared.servers.is_empty())
        };
        match self {
            Self::RequestFriend { remote, .. } | Self::AcceptFriend { remote, .. } => {
                signed && remote.is_some()
            }
            Self::RemoveFriend { other } => signed && declared(other.as_str()),
            Self::PublishDocument { .. } | Self::PublishTag { .. } => {
                signed
                    && matches!(
                        Viewer::resolve(directory, auth, caller, now),
                        Ok(Viewer::Account(me)) if declared(&me)
                    )
            }
            _ => false,
        }
    }
}

/// Something an action signed, for the caller to queue for another server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outbound {
    /// The other server: an endpoint ticket or a bare node ID.
    pub target: String,
    /// The signed payload.
    pub payload: Payload,
}

/// What became of one of the viewer's envelopes in the outbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryView {
    /// `friend request` or `friend acceptance`.
    pub kind: String,
    /// The account the envelope is for.
    pub to: String,
    /// `not yet delivered`, `delivered`, `refused: REASON`, or `gave up: REASON`.
    pub status: String,
}

/// The viewer's own envelopes in the outbox. The admin sees all of them.
#[must_use]
pub fn deliveries(outbox: &Outbox, viewer: &str) -> Vec<DeliveryView> {
    outbox
        .entries()
        .filter_map(|entry| {
            let Payload::Envelope(envelope) = &entry.payload else {
                return None;
            };
            let shown = match viewer {
                "admin" => true,
                "anonymous" => false,
                account => envelope.from == account,
            };
            shown.then(|| delivery(entry, envelope))
        })
        .collect()
}

fn delivery(entry: &Entry, envelope: &Envelope) -> DeliveryView {
    let kind = match envelope.kind {
        EnvelopeKind::FriendRequest => "friend request",
        EnvelopeKind::FriendAccept => "friend acceptance",
    };
    let reason = entry.last_error.as_deref().unwrap_or("no reason given");
    let status = match entry.finish {
        None => "not yet delivered".to_owned(),
        Some(Finish::Delivered) => "delivered".to_owned(),
        Some(Finish::Refused) => format!("refused: {reason}"),
        Some(Finish::GaveUp) => format!("gave up: {reason}"),
    };
    DeliveryView {
        kind: kind.to_owned(),
        to: envelope.to.clone(),
        status,
    }
}

/// An event waiting on missing dependencies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingView {
    /// The event ID.
    pub id: String,
    /// The missing dependency hash.
    pub missing: String,
    /// The reason formatted as `waiting: missing <hash>`.
    pub reason: String,
}

impl WaitingView {
    /// Create a waiting event view with its reason formatted as `waiting: missing <hash>`.
    #[must_use]
    pub fn new(id: impl Into<String>, missing: impl Into<String>) -> Self {
        let missing = missing.into();
        Self {
            id: id.into(),
            reason: format!("waiting: missing {missing}"),
            missing,
        }
    }
}

/// An event voided in causal order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidedView {
    /// The event ID.
    pub id: String,
    /// The voiding authority or removal hash.
    #[serde(alias = "voided_by", alias = "authority")]
    pub removal: String,
    /// The reason formatted as `voided: concurrent with <hash>`.
    pub reason: String,
}

impl VoidedView {
    /// Create a voided event view with its reason formatted as `voided: concurrent with <hash>`.
    #[must_use]
    pub fn new(id: impl Into<String>, removal: impl Into<String>) -> Self {
        let removal = removal.into();
        Self {
            id: id.into(),
            reason: format!("voided: concurrent with {removal}"),
            removal,
        }
    }

    /// The voiding authority or removal hash.
    #[must_use]
    pub fn voided_by(&self) -> &str {
        &self.removal
    }

    /// The voiding authority or removal hash.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.removal
    }
}

/// A chain frozen due to a fork.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenView {
    /// The author or event ID.
    #[serde(alias = "author")]
    pub id: String,
    /// The sequence number where the fork occurred.
    pub seq: u64,
    /// The fork proof hash.
    pub proof: String,
    /// The reason formatted as `frozen: fork at seq <n>`.
    pub reason: String,
}

impl FrozenView {
    /// Create a frozen chain view with its reason formatted as `frozen: fork at seq <n>`.
    #[must_use]
    pub fn new(id: impl Into<String>, seq: u64, proof: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            seq,
            proof: proof.into(),
            reason: format!("frozen: fork at seq {seq}"),
        }
    }

    /// The author or event ID.
    #[must_use]
    pub fn author(&self) -> &str {
        &self.id
    }
}

/// One line typed at an explorer.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// Nothing but spaces.
    Blank,
    /// `help`.
    Help,
    /// `quit` or `exit`.
    Quit,
    /// A directory action.
    Action(DirectoryAction),
}

/// The commands the SSH explorer accepts, one per line.
pub const HELP: &str = "\
commands:
  view                                show the directory
  signup NAME                         create an account; its credential is printed once
  keysignup NAME                      create an account for the key this login uses
  session                             open a session as the current account
  signout                             end the session, and drop admin rights for this login
  addkey HEX | removekey HEX          add or remove a key on your account
  addemail ADDR | removeemail ADDR    mail a code to add an address, or remove one
  confirmemail ADDR CODE              confirm an address with its mailed code
  signin ADDR                         mail a sign-in code to a known address
  confirmsignin ADDR CODE             trade the code for a session
  group new SCOPES NAME | DESC        create a group; SCOPES is comma-separated, or -
  group update ID SCOPES NAME | DESC  rename, redescribe or regrant a group
  group public ID yes|no              show a group to anonymous viewers
  group delete ID
  group member ID account:ID|group:N LEVEL|none
  friend request ACCOUNT [at URL for WORLD]   ask an account; a remote one needs its server and world
  friend accept ACCOUNT [at URL for WORLD]    accept a request, likewise for a remote requester
  friend remove ACCOUNT
  petname set ACCOUNT NAME            give an account a name only you see
  petname rename ACCOUNT NAME         change that name
  petname remove ACCOUNT              forget it
  receive ENVELOPE_JSON               apply a friend envelope from another server
  publish document MEDIA_TYPE JSON    sign a JSON document as you, and push it to your home servers
  publish tag SUBJECT NAME [VALUE]    sign a label on an artifact by its hash, such as author
  verify ACCOUNT                      admin only
  help, quit";

/// Read one line typed at an explorer. Both SSH and the HTML explorer build
/// their actions through [`action_from_fields`], so the two agree on every
/// name and format.
///
/// # Errors
///
/// Fails with a usage message for an unknown command or a wrong argument count.
pub fn parse_line(line: &str) -> Result<Line> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(Line::Blank);
    }
    let (word, rest) = split_first(line);
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (action, pairs) = match word {
        "help" | "?" => {
            no_args(&words, word)?;
            return Ok(Line::Help);
        }
        "quit" | "exit" => {
            no_args(&words, word)?;
            return Ok(Line::Quit);
        }
        "view" => {
            no_args(&words, "view")?;
            ("view", Vec::new())
        }
        "signup" => ("sign_up", vec![("name", text_arg(rest, "signup NAME")?)]),
        "keysignup" => (
            "sign_up_key",
            vec![("name", text_arg(rest, "keysignup NAME")?)],
        ),
        "session" => {
            no_args(&words, "session")?;
            ("open_session", Vec::new())
        }
        "signout" => {
            no_args(&words, "signout")?;
            ("sign_out", Vec::new())
        }
        "addkey" => {
            let [key] = words_n(&words, "addkey HEX")?;
            ("add_key", vec![("key", key)])
        }
        "removekey" => {
            let [key] = words_n(&words, "removekey HEX")?;
            ("remove_key", vec![("key", key)])
        }
        "addemail" => {
            let [address] = words_n(&words, "addemail ADDRESS")?;
            ("add_email", vec![("address", address)])
        }
        "removeemail" => {
            let [address] = words_n(&words, "removeemail ADDRESS")?;
            ("remove_email", vec![("address", address)])
        }
        "confirmemail" => {
            let [address, code] = words_n(&words, "confirmemail ADDRESS CODE")?;
            ("confirm_email", vec![("address", address), ("code", code)])
        }
        "signin" => {
            let [address] = words_n(&words, "signin ADDRESS")?;
            ("sign_in_email", vec![("address", address)])
        }
        "confirmsignin" => {
            let [address, code] = words_n(&words, "confirmsignin ADDRESS CODE")?;
            (
                "confirm_sign_in",
                vec![("address", address), ("code", code)],
            )
        }
        "verify" => {
            let [account] = words_n(&words, "verify ACCOUNT")?;
            ("verify", vec![("account", account)])
        }
        "receive" => (
            "receive",
            vec![("envelope", text_arg(rest, "receive ENVELOPE_JSON")?)],
        ),
        "publish" => match split_first(rest) {
            ("document", tail) => {
                let (media_type, json) = split_first(tail);
                if media_type.is_empty() || json.is_empty() {
                    bail!("usage: publish document MEDIA_TYPE JSON");
                }
                (
                    "publish_document",
                    vec![
                        ("media_type", media_type.to_owned()),
                        ("content", json.to_owned()),
                    ],
                )
            }
            ("tag", tail) => {
                let (subject, tail) = split_first(tail);
                let (name, value) = split_first(tail);
                if subject.is_empty() || name.is_empty() {
                    bail!("usage: publish tag SUBJECT NAME [VALUE]");
                }
                let mut pairs = vec![("subject", subject.to_owned()), ("name", name.to_owned())];
                if !value.is_empty() {
                    pairs.push(("value", value.to_owned()));
                }
                ("publish_tag", pairs)
            }
            _ => bail!("publish takes document or tag"),
        },
        "friend" => match split_first(rest) {
            ("request", tail) => {
                let (to, remote) =
                    friend_target(tail, "friend request ACCOUNT [at URL for WORLD]")?;
                ("request_friend", friend_pairs("to", to, remote))
            }
            ("accept", tail) => {
                let (from, remote) =
                    friend_target(tail, "friend accept ACCOUNT [at URL for WORLD]")?;
                ("accept_friend", friend_pairs("from", from, remote))
            }
            ("remove", tail) => {
                let [other] = words_n(&split_words(tail), "friend remove ACCOUNT")?;
                ("remove_friend", vec![("other", other)])
            }
            _ => bail!("friend takes request, accept or remove"),
        },
        "petname" => match split_first(rest) {
            ("set", tail) => {
                let (account, name) = petname_args(tail, "petname set ACCOUNT NAME")?;
                ("set_petname", vec![("account", account), ("name", name)])
            }
            ("rename", tail) => {
                let (account, name) = petname_args(tail, "petname rename ACCOUNT NAME")?;
                ("rename_petname", vec![("account", account), ("name", name)])
            }
            ("remove", tail) => {
                let [account] = words_n(&split_words(tail), "petname remove ACCOUNT")?;
                ("remove_petname", vec![("account", account)])
            }
            _ => bail!("petname takes set, rename or remove"),
        },
        "group" => group_command(rest)?,
        other => bail!("unknown command {other}; type help"),
    };
    let mut fields: BTreeMap<String, String> = pairs
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    fields.insert("action".to_owned(), action.to_owned());
    Ok(Line::Action(action_from_fields(&fields)?))
}

/// `ACCOUNT`, or `ACCOUNT at URL for WORLD` for an account on another server.
fn friend_target(tail: &str, usage: &str) -> Result<(String, Option<(String, String)>)> {
    match split_words(tail).as_slice() {
        [account] => Ok(((*account).to_owned(), None)),
        [account, "at", server, "for", world] => Ok((
            (*account).to_owned(),
            Some(((*server).to_owned(), (*world).to_owned())),
        )),
        _ => bail!("usage: {usage}"),
    }
}

fn friend_pairs(
    key: &'static str,
    account: String,
    remote: Option<(String, String)>,
) -> Vec<(&'static str, String)> {
    let mut pairs = vec![(key, account)];
    if let Some((node, audience)) = remote {
        pairs.push(("node", node));
        pairs.push(("audience", audience));
    }
    pairs
}

fn group_command(rest: &str) -> Result<(&'static str, Vec<(&'static str, String)>)> {
    let (sub, tail) = split_first(rest);
    Ok(match sub {
        "new" => {
            let (scopes, name, description) = scoped(tail)?;
            (
                "create_group",
                vec![
                    ("scopes", scopes),
                    ("name", name),
                    ("description", description),
                ],
            )
        }
        "update" => {
            let (id, tail) = split_first(tail);
            let (scopes, name, description) = scoped(tail)?;
            (
                "update_group",
                vec![
                    ("group", id.to_owned()),
                    ("scopes", scopes),
                    ("name", name),
                    ("description", description),
                ],
            )
        }
        "public" => {
            let [group, public] = words_n(&split_words(tail), "group public ID yes|no")?;
            ("set_public", vec![("group", group), ("public", public)])
        }
        "delete" => {
            let [group] = words_n(&split_words(tail), "group delete ID")?;
            ("delete_group", vec![("group", group)])
        }
        "member" => {
            let [group, member, level] = words_n(
                &split_words(tail),
                "group member ID account:ID|group:N LEVEL|none",
            )?;
            (
                "set_member",
                vec![("group", group), ("member", member), ("level", level)],
            )
        }
        _ => bail!("group takes new, update, public, delete or member"),
    })
}

/// `SCOPES NAME | DESCRIPTION`, the description optional.
fn scoped(text: &str) -> Result<(String, String, String)> {
    let (head, description) = text.split_once('|').unwrap_or((text, ""));
    let (scopes, name) = split_first(head);
    if scopes.is_empty() || name.is_empty() {
        bail!("expected SCOPES NAME | DESCRIPTION");
    }
    Ok((
        scopes.to_owned(),
        name.to_owned(),
        description.trim().to_owned(),
    ))
}

fn text_arg(rest: &str, usage: &str) -> Result<String> {
    let text = rest.trim();
    if text.is_empty() {
        bail!("usage: {usage}");
    }
    Ok(text.to_owned())
}

/// The no-argument commands (`view`, `session`, `signout`, `help`,
/// `quit` and their aliases) refuse any trailing text instead of
/// silently ignoring it (#1803): a mistyped or pasted line must not
/// perform an action the user did not ask for -- the worst case is
/// `signout junk` ending a session the user expected to be refused.
fn no_args(words: &[&str], command: &str) -> Result<()> {
    if words.is_empty() {
        Ok(())
    } else {
        bail!("usage: {command} (takes no arguments)")
    }
}

fn words_n<const N: usize>(words: &[&str], usage: &str) -> Result<[String; N]> {
    if words.len() != N {
        bail!("usage: {usage}");
    }
    Ok(std::array::from_fn(|index| words[index].to_owned()))
}

fn split_words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

fn petname_args(tail: &str, usage: &str) -> Result<(String, String)> {
    let (account, name) = split_first(tail);
    if account.is_empty() {
        bail!("usage: {usage}");
    }
    Ok((account.to_owned(), text_arg(name, usage)?))
}

fn split_first(text: &str) -> (&str, &str) {
    let text = text.trim();
    match text.split_once(char::is_whitespace) {
        Some((first, rest)) => (first, rest.trim()),
        None => (text, ""),
    }
}

fn field<'a>(fields: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str> {
    fields
        .get(key)
        .map(String::as_str)
        .with_context(|| format!("missing {key}"))
}

fn parse_id(text: &str) -> Result<u64> {
    text.parse()
        .with_context(|| format!("{text:?} is not a group ID"))
}

fn parse_bool(text: &str) -> Result<bool> {
    match text {
        "yes" | "on" | "true" => Ok(true),
        "no" | "off" | "false" => Ok(false),
        other => bail!("expected yes or no, not {other:?}"),
    }
}

fn parse_scopes(text: &str) -> Vec<String> {
    if text == "-" {
        return Vec::new();
    }
    text.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_level(text: &str) -> Result<Option<Level>> {
    Ok(Some(match text {
        "" | "none" => return Ok(None),
        "access" => Level::Access,
        "read" => Level::Read,
        "write" => Level::Write,
        "manage" => Level::Manage,
        "moderator" => Level::Moderator,
        "admin" => Level::Admin,
        other => bail!("unknown level {other:?}"),
    }))
}

fn parse_member(text: &str) -> Result<Member> {
    if let Some(id) = text.strip_prefix("account:") {
        return Ok(Member::Account { id: id.to_owned() });
    }
    if let Some(id) = text.strip_prefix("group:") {
        return Ok(Member::Group { id: parse_id(id)? });
    }
    bail!("a member is account:ID or group:N, not {text:?}")
}

/// The server and world a friend action names. Absent or blank fields mean the
/// account is on this server.
fn remote_of(fields: &BTreeMap<String, String>) -> Result<Option<RemoteFriend>> {
    let node = fields
        .get("node")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let audience = fields
        .get("audience")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    match (node, audience) {
        (None, None) => Ok(None),
        (Some(node), Some(audience)) => {
            check_target(node)?;
            Ok(Some(RemoteFriend {
                node: node.to_owned(),
                audience: audience.to_owned(),
            }))
        }
        _ => bail!(
            "a friend on another server needs both its node (a ticket or node ID) and its world ID"
        ),
    }
}

/// Build an action from named fields. The field `action` names it, in the
/// `snake_case` of the variant, and the rest are the variant's fields. Lists
/// are comma-separated, and `-` is an empty list.
///
/// # Errors
///
/// Fails for an unknown action, a missing field, or a malformed value.
pub fn action_from_fields(fields: &BTreeMap<String, String>) -> Result<DirectoryAction> {
    let action = field(fields, "action")?;
    Ok(match action {
        "view" => DirectoryAction::View,
        "sign_up" => DirectoryAction::SignUp {
            name: field(fields, "name")?.to_owned(),
        },
        "sign_up_key" => DirectoryAction::SignUpKey {
            name: field(fields, "name")?.to_owned(),
        },
        "open_session" => DirectoryAction::OpenSession,
        "sign_out" => DirectoryAction::SignOut,
        "add_key" => DirectoryAction::AddKey {
            key: field(fields, "key")?.to_owned(),
        },
        "remove_key" => DirectoryAction::RemoveKey {
            key: field(fields, "key")?.to_owned(),
        },
        "add_email" => DirectoryAction::AddEmail {
            address: field(fields, "address")?.to_owned(),
        },
        "confirm_email" => DirectoryAction::ConfirmEmail {
            address: field(fields, "address")?.to_owned(),
            code: field(fields, "code")?.to_owned(),
        },
        "remove_email" => DirectoryAction::RemoveEmail {
            address: field(fields, "address")?.to_owned(),
        },
        "sign_in_email" => DirectoryAction::SignInEmail {
            address: field(fields, "address")?.to_owned(),
        },
        "confirm_sign_in" => DirectoryAction::ConfirmSignIn {
            address: field(fields, "address")?.to_owned(),
            code: field(fields, "code")?.to_owned(),
        },
        "set_petname" => DirectoryAction::SetPetname {
            account: field(fields, "account")?.to_owned(),
            name: field(fields, "name")?.to_owned(),
        },
        "rename_petname" => DirectoryAction::RenamePetname {
            account: field(fields, "account")?.to_owned(),
            name: field(fields, "name")?.to_owned(),
        },
        "remove_petname" => DirectoryAction::RemovePetname {
            account: field(fields, "account")?.to_owned(),
        },
        "create_group" => DirectoryAction::CreateGroup {
            name: field(fields, "name")?.to_owned(),
            description: fields.get("description").cloned().unwrap_or_default(),
            scopes: parse_scopes(field(fields, "scopes")?),
        },
        "update_group" => DirectoryAction::UpdateGroup {
            group: parse_id(field(fields, "group")?)?,
            name: field(fields, "name")?.to_owned(),
            description: fields.get("description").cloned().unwrap_or_default(),
            scopes: parse_scopes(field(fields, "scopes")?),
        },
        "set_public" => DirectoryAction::SetPublic {
            group: parse_id(field(fields, "group")?)?,
            public: parse_bool(field(fields, "public")?)?,
        },
        "delete_group" => DirectoryAction::DeleteGroup {
            group: parse_id(field(fields, "group")?)?,
        },
        "set_member" => DirectoryAction::SetMember {
            group: parse_id(field(fields, "group")?)?,
            member: parse_member(field(fields, "member")?)?,
            level: parse_level(fields.get("level").map_or("", String::as_str))?,
        },
        "request_friend" => DirectoryAction::RequestFriend {
            to: field(fields, "to")?.to_owned(),
            remote: remote_of(fields)?,
        },
        "accept_friend" => DirectoryAction::AcceptFriend {
            from: field(fields, "from")?.to_owned(),
            remote: remote_of(fields)?,
        },
        "remove_friend" => DirectoryAction::RemoveFriend {
            other: field(fields, "other")?.to_owned(),
        },
        "publish_document" => DirectoryAction::PublishDocument {
            media_type: field(fields, "media_type")?.to_owned(),
            content: id_core::json_unique::from_slice_without_duplicate_keys(
                field(fields, "content")?.as_bytes(),
            )
            .context("content is not valid JSON")?,
            after: after_of(fields),
        },
        "publish_tag" => DirectoryAction::PublishTag {
            subject: field(fields, "subject")?.to_owned(),
            name: field(fields, "name")?.to_owned(),
            value: fields.get("value").cloned(),
            after: after_of(fields),
        },
        "receive" => DirectoryAction::Receive {
            envelope: id_core::json_unique::from_slice_without_duplicate_keys(
                field(fields, "envelope")?.as_bytes(),
            )
            .context("envelope is not valid JSON")?,
        },
        "verify" => DirectoryAction::Verify {
            account: field(fields, "account")?.to_owned(),
        },
        other => bail!("unknown action {other:?}"),
    })
}

fn after_of(fields: &BTreeMap<String, String>) -> Vec<String> {
    fields.get("after").map_or_else(Vec::new, |list| {
        list.split(',')
            .map(str::trim)
            .filter(|hash| !hash.is_empty())
            .map(str::to_owned)
            .collect()
    })
}

/// The result of an action: the view afterwards, and anything the action
/// produced that the caller must hand on.
#[derive(Clone, Serialize)]
pub struct DirectoryOutcome {
    /// What the viewer may see afterwards.
    pub view: DirectoryView,
    /// The new account's credential, set only by sign-up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    /// Whether a message was handed to the mail sink for this action.
    pub mailed: bool,
    /// A session token, set when a session opens. Shown once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// A message to send. Never serialized: it carries a code.
    #[serde(skip)]
    pub mail: Option<Mail>,
    /// Envelopes and artifacts to queue for other servers. Never serialized.
    #[serde(skip)]
    pub outbound: Vec<Outbound>,
    /// The change behind `outbound`, not yet applied. The caller queues the
    /// envelope, applies this, and then re-reads the view, which above predates
    /// the change. Never serialized.
    #[serde(skip)]
    pub pending: Option<DirectoryEntry>,
    /// What receiving an envelope did. Never serialized.
    #[serde(skip)]
    pub received: Option<Received>,
    /// What receiving an artifact did. Never serialized.
    #[serde(skip)]
    pub stored: Option<Stored>,
    /// The artifact a publish signed. Never serialized.
    #[serde(skip)]
    pub published: Option<SignedArtifact>,
    /// The artifacts read by [`DirectoryAction::ReadArtifacts`]. Never serialized.
    #[serde(skip)]
    pub artifact_page: Option<Vec<SignedArtifact>>,
}

impl std::fmt::Debug for DirectoryOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectoryOutcome")
            .field("view", &self.view)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "[REDACTED]"),
            )
            .field("session", &self.session.as_ref().map(|_| "[REDACTED]"))
            .field("mailed", &self.mailed)
            .field("mail", &self.mail.as_ref().map(|_| "[REDACTED]"))
            .field("outbound", &self.outbound)
            .field("pending", &self.pending)
            .field("received", &self.received)
            .field("stored", &self.stored)
            .field("published", &self.published.as_ref().map(|_| "[SIGNED]"))
            .field("artifact_page", &self.artifact_page.as_ref().map(Vec::len))
            .finish()
    }
}

/// Apply an action for a caller and return what that caller may see afterwards.
///
/// # Errors
///
/// Fails with a [`Refusal`] when the caller may not do the action, and with a
/// plain error for input that is malformed.
pub fn run(
    directory: &mut Directory,
    petnames: &mut Petnames,
    auth: &mut DirectoryAuth,
    caller: &Caller,
    world: &str,
    now: u64,
    action: DirectoryAction,
) -> Result<DirectoryOutcome> {
    run_with_envelope_boundary_gate(directory, petnames, auth, caller, world, now, action, None)
}

/// Apply an action after checking the shared federation boundary before an
/// action that will create outbound payloads mutates the directory. The outbox
/// checks the actual payload again before durable enqueue and on every retry.
pub fn run_with_envelope_boundary_gate(
    directory: &mut Directory,
    petnames: &mut Petnames,
    auth: &mut DirectoryAuth,
    caller: &Caller,
    world: &str,
    now: u64,
    action: DirectoryAction,
    envelope_boundary_gate: Option<&dyn EnvelopeBoundaryGate>,
) -> Result<DirectoryOutcome> {
    let mut viewer = Viewer::resolve(directory, auth, caller, now)?;
    let mut credential = None;
    let mut session = None;
    let mut mail = None;
    let mut outbound = Vec::new();
    let mut pending = None;
    let mut received = None;
    let mut stored = None;
    let mut published = None;
    let mut artifact_page = None;
    match action {
        DirectoryAction::View => {}
        DirectoryAction::SignUp { name } => {
            let (secret, _) = directory.sign_up(&name)?;
            viewer = Viewer::Account(
                directory
                    .account_for(&secret)
                    .context("new account vanished")?,
            );
            credential = Some(secret);
        }
        DirectoryAction::SignUpKey { name } => {
            let key = caller
                .key
                .as_deref()
                .context("signing up with a key needs a request signed with that key")?;
            directory.sign_up_keyed(key, &name)?;
            viewer = Viewer::Account(normalize_key(key)?);
        }
        DirectoryAction::OpenSession => {
            let principal = match &viewer {
                Viewer::Admin => Principal::Admin,
                Viewer::Account(id) => Principal::Account(id.clone()),
                Viewer::Anonymous => return Err(unauthenticated("sign in first")),
            };
            session = Some(auth.open_session(principal, now)?);
        }
        DirectoryAction::SignOut => {
            if let Some(token) = &caller.session {
                auth.close_session(token);
            }
            viewer = Viewer::Anonymous;
        }
        DirectoryAction::SetPetname { account, name } => {
            let me = signed_in(&viewer)?;
            let account = known_account(directory, &account)?;
            petnames.set(me, &account, &name, alleged_names(directory))?;
        }
        DirectoryAction::RenamePetname { account, name } => {
            let me = signed_in(&viewer)?;
            let account = known_account(directory, &account)?;
            petnames.rename(me, &account, &name, alleged_names(directory))?;
        }
        DirectoryAction::RemovePetname { account } => {
            let me = signed_in(&viewer)?;
            petnames.remove(me, &account)?;
        }
        DirectoryAction::AddKey { key } => {
            let me = signed_in(&viewer)?;
            let key = normalize_key(&key)?;
            if caller.key.as_deref() != Some(key.as_str()) {
                return Err(Refusal::Forbidden(
                    "sign the request with the key you are adding".to_owned(),
                )
                .into());
            }
            directory.add_key(Actor::Account(me), me, &key)?;
        }
        DirectoryAction::RemoveKey { key } => {
            let me = signed_in(&viewer)?;
            directory.remove_key(Actor::Account(me), me, &key)?;
        }
        DirectoryAction::AddEmail { address } => {
            let me = signed_in(&viewer)?;
            let address = normalize_email(&address)?;
            if directory
                .account_for_email(&address)
                .is_some_and(|holder| holder.as_str() != me)
            {
                return Err(Refusal::Conflict(
                    "that address already belongs to an account".to_owned(),
                )
                .into());
            }
            let code = auth.issue_code(
                Purpose::Confirm {
                    account: me.to_owned(),
                },
                &address,
                now,
            )?;
            mail = Some(code_mail(&address, &code, "confirm your address"));
        }
        DirectoryAction::ConfirmEmail { address, code } => {
            let me = signed_in(&viewer)?;
            let address = normalize_email(&address)?;
            match auth.check_code(&address, PurposeKind::Confirm, &code, now)? {
                Purpose::Confirm { account } if account == me => {}
                _ => return Err(unauthenticated("no matching code")),
            }
            directory.confirm_email(Actor::Server, me, &address)?;
        }
        DirectoryAction::RemoveEmail { address } => {
            let me = signed_in(&viewer)?;
            directory.remove_email(Actor::Account(me), me, &address)?;
        }
        DirectoryAction::SignInEmail { address } => {
            let address = normalize_email(&address)?;
            if let Some(account) = directory.account_for_email(&address)
                && let Ok(code) = auth.issue_code(Purpose::SignIn { account }, &address, now)
            {
                mail = Some(code_mail(&address, &code, "sign-in code"));
            }
        }
        DirectoryAction::ConfirmSignIn { address, code } => {
            let address = normalize_email(&address)?;
            match auth.check_code(&address, PurposeKind::SignIn, &code, now)? {
                Purpose::SignIn { account } => {
                    session = Some(auth.open_session(Principal::Account(account.clone()), now)?);
                    viewer = Viewer::Account(account);
                }
                Purpose::Confirm { .. } => return Err(unauthenticated("no matching code")),
            }
        }
        DirectoryAction::CreateGroup {
            name,
            description,
            scopes,
        } => {
            let me = signed_in(&viewer)?;
            let scopes = scopes_of(&scopes)?;
            within_ceiling(directory, Actor::Account(me), scopes)?;
            directory.create_group(me, &name, &description, scopes)?;
        }
        DirectoryAction::UpdateGroup {
            group,
            name,
            description,
            scopes,
        } => {
            let actor = actor_of(&viewer)?;
            let scopes = scopes_of(&scopes)?;
            within_ceiling(directory, actor, scopes)?;
            directory.update_group(actor, group, &name, &description, scopes)?;
        }
        DirectoryAction::SetPublic { group, public } => {
            directory.set_public(actor_of(&viewer)?, group, public)?;
        }
        DirectoryAction::DeleteGroup { group } => {
            directory.delete_group(actor_of(&viewer)?, group)?;
        }
        DirectoryAction::SetMember {
            group,
            member,
            level,
        } => {
            directory.set_member(actor_of(&viewer)?, group, member, level)?;
        }
        DirectoryAction::RequestFriend { to, remote } => {
            let me = signed_in(&viewer)?;
            match remote {
                None => {
                    directory.request_friend_as(me, &to)?;
                }
                Some(remote) => {
                    let credential = sender_credential(caller)?;
                    check_envelope_boundary(envelope_boundary_gate, me, Some(&remote.audience))?;
                    let (envelope, entry) =
                        directory.prepare_request_friend(credential, &to, &remote.audience, now)?;
                    outbound.push(outbound_to(&remote, envelope));
                    pending = Some(entry);
                }
            }
        }
        DirectoryAction::AcceptFriend { from, remote } => {
            let me = signed_in(&viewer)?;
            match remote {
                None => {
                    directory.accept_friend_as(me, &from)?;
                }
                Some(remote) => {
                    let credential = sender_credential(caller)?;
                    check_envelope_boundary(envelope_boundary_gate, me, Some(&remote.audience))?;
                    let (envelope, entry) = directory.prepare_accept_friend(
                        credential,
                        &from,
                        &remote.audience,
                        now,
                    )?;
                    outbound.push(outbound_to(&remote, envelope));
                    pending = Some(entry);
                }
            }
        }
        DirectoryAction::RemoveFriend { other } => {
            let me = signed_in(&viewer)?;
            match sender_credential(caller) {
                Ok(credential) => {
                    if directory.are_friends(me, &other)
                        && directory
                            .artifacts()
                            .declared(&other)
                            .is_some_and(|declared| !declared.servers.is_empty())
                    {
                        check_envelope_boundary(envelope_boundary_gate, me, None)?;
                    }
                    let artifact = directory.remove_friend(credential, &other)?;
                    outbound.extend(artifact_outbound(directory, &other, &artifact));
                }
                Err(_) => {
                    directory.remove_friend_as(me, &other)?;
                }
            }
        }
        DirectoryAction::Receive { envelope } => {
            // Re-evaluate the shared boundary on the serialized actor path,
            // immediately before the directory's own signature, audience,
            // replay, expiry, recipient and request-limit checks. The network
            // protocol also checks before leasing this world; policy may have
            // changed while that lease was being acquired.
            check_envelope_boundary(
                envelope_boundary_gate,
                &envelope.from,
                Some(&envelope.audience),
            )?;
            received = Some(directory.receive(&envelope, world, now)?);
        }
        DirectoryAction::ReceiveArtifact { artifact } => {
            stored = Some(directory.receive_artifact(&artifact)?);
        }
        DirectoryAction::ReadArtifacts { account, after } => {
            artifact_page = Some(directory.artifacts().page(&account, after));
        }
        DirectoryAction::PublishDocument {
            media_type,
            content,
            after,
        } => {
            let me = signed_in(&viewer)?;
            let credential = sender_credential(caller)?;
            if directory
                .artifacts()
                .declared(me)
                .is_some_and(|declared| !declared.servers.is_empty())
            {
                check_envelope_boundary(envelope_boundary_gate, me, None)?;
            }
            let artifact = directory.publish_document(credential, &media_type, content, after)?;
            outbound.extend(artifact_outbound(directory, me, &artifact));
            published = Some(artifact);
        }
        DirectoryAction::PublishTag {
            subject,
            name,
            value,
            after,
        } => {
            let me = signed_in(&viewer)?;
            let credential = sender_credential(caller)?;
            if directory
                .artifacts()
                .declared(me)
                .is_some_and(|declared| !declared.servers.is_empty())
            {
                check_envelope_boundary(envelope_boundary_gate, me, None)?;
            }
            let artifact = directory.publish_tag(credential, &subject, &name, value, after)?;
            outbound.extend(artifact_outbound(directory, me, &artifact));
            published = Some(artifact);
        }
        DirectoryAction::Verify { account } => {
            directory.verify_account(actor_of(&viewer)?, &account)?;
        }
    }
    Ok(DirectoryOutcome {
        view: view(directory, petnames, &viewer),
        credential,
        session,
        mailed: false,
        mail,
        outbound,
        pending,
        received,
        stored,
        published,
        artifact_page,
    })
}

fn check_envelope_boundary(
    gate: Option<&dyn EnvelopeBoundaryGate>,
    subject: &str,
    world: Option<&str>,
) -> Result<()> {
    if let Some(gate) = gate {
        let outcome = gate.check_envelope(subject, world);
        if !outcome.is_allow() {
            return Err(Refusal::Forbidden(format!(
                "bridge/federation boundary refused ({})",
                outcome.name()
            ))
            .into());
        }
    }
    Ok(())
}

fn unauthenticated(message: &str) -> anyhow::Error {
    anyhow!(Refusal::Unauthenticated(message.to_owned()))
}

fn sender_credential(caller: &Caller) -> Result<&str> {
    caller.credential.as_deref().ok_or_else(|| {
        unauthenticated("sending to an account on another server needs your credential")
    })
}

fn outbound_to(remote: &RemoteFriend, envelope: Envelope) -> Outbound {
    Outbound {
        target: remote.node.clone(),
        payload: Payload::Envelope(envelope),
    }
}

/// The artifact pushed to each home server `account` declared.
fn artifact_outbound(
    directory: &Directory,
    account: &str,
    artifact: &SignedArtifact,
) -> Vec<Outbound> {
    directory
        .artifacts()
        .declared(account)
        .map_or_else(Vec::new, |declared| {
            declared
                .servers
                .into_iter()
                .map(|server| Outbound {
                    target: server.endpoint,
                    payload: Payload::Artifact(artifact.clone()),
                })
                .collect()
        })
}

fn signed_in(viewer: &Viewer) -> Result<&str> {
    match viewer {
        Viewer::Account(id) => Ok(id),
        Viewer::Anonymous | Viewer::Admin => Err(unauthenticated("sign in as an account first")),
    }
}

fn actor_of(viewer: &Viewer) -> Result<Actor<'_>> {
    match viewer {
        Viewer::Admin => Ok(Actor::Server),
        Viewer::Account(id) => Ok(Actor::Account(id)),
        Viewer::Anonymous => Err(unauthenticated("sign in first")),
    }
}

fn scopes_of(names: &[String]) -> Result<WorldScopes> {
    WorldScopes::from_names(names.iter().map(String::as_str)).context("unknown permission name")
}

/// An account may only grant permissions it holds itself; the admin is not held to this.
fn within_ceiling(directory: &Directory, actor: Actor<'_>, scopes: WorldScopes) -> Result<()> {
    if let Actor::Account(id) = actor
        && !directory.ceiling(id).implied().contains(scopes)
    {
        return Err(Refusal::Forbidden(
            "a group cannot grant permissions you do not hold".to_owned(),
        )
        .into());
    }
    Ok(())
}

fn code_mail(address: &str, code: &str, subject: &str) -> Mail {
    Mail {
        to: address.to_owned(),
        subject: format!("id: {subject}"),
        body: format!("Your code is {code}. It works for 15 minutes.\n"),
    }
}

fn known_account(directory: &Directory, account: &str) -> Result<String> {
    let id = normalize_key(account)?;
    if directory.account(&id).is_none() {
        return Err(Refusal::NotFound("no account has that ID".to_owned()).into());
    }
    Ok(id)
}

fn alleged_names(directory: &Directory) -> Vec<(&str, &str)> {
    directory
        .accounts()
        .map(|account| (account.id.as_str(), account.name.as_str()))
        .collect()
}

fn view(directory: &Directory, petnames: &Petnames, viewer: &Viewer) -> DirectoryView {
    let (label, me, admin) = match viewer {
        Viewer::Anonymous => ("anonymous".to_owned(), None, false),
        Viewer::Account(id) => (id.clone(), Some(id.as_str()), false),
        Viewer::Admin => ("admin".to_owned(), None, true),
    };
    let accounts = directory
        .accounts()
        .map(|account| {
            let own = admin || me == Some(account.id.as_str());
            let pending = own.then(|| directory.pending_for(&account.id));
            AccountView {
                id: account.id.clone(),
                name: account.name.clone(),
                petname: match viewer {
                    Viewer::Account(me) => petnames.get(me, &account.id).map(str::to_owned),
                    Viewer::Anonymous | Viewer::Admin => None,
                },
                verified: own.then(|| directory.is_verified(&account.id)),
                keys: own.then(|| account.keys.iter().cloned().collect()),
                emails: own.then(|| account.emails.iter().cloned().collect()),
                scopes: own.then(|| scope_names(directory.ceiling(&account.id))),
                friends: own.then(|| directory.friends_of(&account.id)),
                incoming: pending.as_ref().map(|(incoming, _)| incoming.clone()),
                outgoing: pending.map(|(_, outgoing)| outgoing),
            }
        })
        .collect();
    let groups = directory
        .groups()
        .filter_map(|group| {
            let level = me.and_then(|id| directory.level_in(id, group.id));
            if !(admin || group.public || level.is_some()) {
                return None;
            }
            let detail = admin || level.is_some_and(|level| level >= Level::Read);
            Some(GroupView {
                id: group.id,
                name: group.name.clone(),
                description: group.description.clone(),
                public: group.public,
                scopes: scope_names(group.scopes),
                level,
                members: detail.then(|| members(directory, group.id)),
            })
        })
        .collect();
    DirectoryView {
        viewer: label,
        accounts,
        groups,
        deliveries: Vec::new(),
        waiting: Vec::new(),
        voided: Vec::new(),
        frozen: Vec::new(),
    }
}

fn members(directory: &Directory, group: u64) -> Vec<MemberView> {
    directory
        .members_of(group)
        .into_iter()
        .map(|(member, level)| {
            let name = match &member {
                Member::Account { id } => directory
                    .account(id)
                    .map_or_else(|| id.clone(), |account| account.name.clone()),
                Member::Group { id } => directory
                    .group(*id)
                    .map_or_else(|| id.to_string(), |group| group.name.clone()),
            };
            MemberView {
                member,
                name,
                level,
            }
        })
        .collect()
}

fn scope_names(scopes: WorldScopes) -> Vec<String> {
    [
        (WorldScopes::JOIN, "join"),
        (WorldScopes::CHAT, "chat"),
        (WorldScopes::HISTORY, "history"),
        (WorldScopes::INPUT, "input"),
        (WorldScopes::DELEGATE, "delegate"),
    ]
    .into_iter()
    .filter(|(bit, _)| scopes.contains(*bit))
    .map(|(_, name)| name.to_owned())
    .collect()
}

/// One page of the friendship adjacency one viewer may see.
///
/// The derived-visibility graph oracle for #13583 pages this type: the
/// page holds only neighbours the viewer is authorized for, its length is
/// the visible count for the page, and [`VisibleAdjacencyPage::has_next`]
/// is the next-page indication. Makes no timing claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleAdjacencyPage {
    /// The visible neighbours on this page, in account-ID order.
    pub neighbours: Vec<String>,
    /// Whether more visible neighbours follow after this page.
    pub has_next: bool,
}

/// The friendship neighbours of `account` that `viewer` may see.
///
/// The reader contract mirrors [`view`]: an account sees exactly its own
/// adjacency, the admin sees every account's adjacency, and anyone else —
/// anonymous viewers, and accounts asking about somebody else's adjacency —
/// sees nothing. Unknown accounts read the same as unauthorized ones, so
/// neither existence form leaks through the query.
#[must_use]
pub fn visible_friends(
    viewer: &Viewer,
    directory: &Directory,
    account: &str,
) -> Vec<String> {
    let authorized = match viewer {
        Viewer::Admin => true,
        Viewer::Account(me) => me.as_str() == account,
        Viewer::Anonymous => false,
    };
    if authorized {
        let mut neighbours = directory.friends_of(account);
        neighbours.sort();
        neighbours
    } else {
        Vec::new()
    }
}

/// How many friendship neighbours of `account` `viewer` may see: the
/// length of [`visible_friends`].
#[must_use]
pub fn visible_friend_count(
    viewer: &Viewer,
    directory: &Directory,
    account: &str,
) -> usize {
    visible_friends(viewer, directory, account).len()
}

/// [`visible_friends`] one page at a time, for the derived-visibility
/// fixture (#13583): a reader walks the visible adjacency of `account`
/// without ever learning about hidden neighbours. `limit` caps the page
/// size; `after` is the neighbour ID that ended the previous page, or
/// [`None`] for the first page.
///
/// The cursor is resolved in the already-filtered visible list, never in
/// the full adjacency: an `after` naming a hidden neighbour — or any ID
/// the viewer may not see — matches nothing and yields an empty page with
/// `has_next` false, the same in every store. A hidden neighbour can
/// therefore never change a page's contents, its count, or its next-page
/// flag. Makes no timing claim.
#[must_use]
pub fn visible_friends_page(
    viewer: &Viewer,
    directory: &Directory,
    account: &str,
    limit: usize,
    after: Option<&str>,
) -> VisibleAdjacencyPage {
    let visible = visible_friends(viewer, directory, account);
    let start = match after {
        None => 0,
        Some(cursor) => match visible.iter().position(|id| id.as_str() == cursor) {
            Some(index) => index + 1,
            None => {
                return VisibleAdjacencyPage {
                    neighbours: Vec::new(),
                    has_next: false,
                };
            }
        },
    };
    let neighbours: Vec<String> = visible.iter().skip(start).take(limit).cloned().collect();
    let has_next = start + neighbours.len() < visible.len();
    VisibleAdjacencyPage {
        neighbours,
        has_next,
    }
}

pub const fn level_name(level: Level) -> &'static str {
    match level {
        Level::Access => "access",
        Level::Read => "read",
        Level::Write => "write",
        Level::Manage => "manage",
        Level::Moderator => "moderator",
        Level::Admin => "admin",
    }
}

fn list(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_owned()
    } else {
        items.join(" ")
    }
}

/// How each account is shown: its viewer's petname, or its alleged name marked unverified.
#[must_use]
pub fn account_labels(accounts: &[AccountView]) -> Vec<Label> {
    let contacts: Vec<Contact<'_>> = accounts
        .iter()
        .map(|account| Contact {
            id: &account.id,
            alleged: &account.name,
            petname: account.petname.as_deref(),
        })
        .collect();
    labels(&contacts)
}

/// The view as plain text, for the SSH explorer.
#[must_use]
pub fn render_text(view: &DirectoryView) -> String {
    let mut lines = vec![
        format!("viewer: {}", view.viewer),
        String::new(),
        "accounts:".to_owned(),
    ];
    if view.accounts.is_empty() {
        lines.push("  (none)".to_owned());
    }
    for (account, label) in view.accounts.iter().zip(account_labels(&view.accounts)) {
        lines.push(format!("  {}  {}", account.id, label.text()));
        let mut details = Vec::new();
        if let Some(verified) = account.verified {
            details.push(format!("verified: {}", if verified { "yes" } else { "no" }));
        }
        if let Some(keys) = &account.keys {
            details.push(format!("keys: {}", list(keys)));
        }
        if let Some(emails) = &account.emails {
            details.push(format!("emails: {}", list(emails)));
        }
        if let Some(scopes) = &account.scopes {
            details.push(format!("scopes: {}", list(scopes)));
        }
        if let Some(friends) = &account.friends {
            details.push(format!("friends: {}", list(friends)));
        }
        if let Some(incoming) = &account.incoming {
            details.push(format!("requests in: {}", list(incoming)));
        }
        if let Some(outgoing) = &account.outgoing {
            details.push(format!("requests out: {}", list(outgoing)));
        }
        if !details.is_empty() {
            lines.push(format!("      {}", details.join("  ")));
        }
    }
    lines.push(String::new());
    lines.push("groups:".to_owned());
    if view.groups.is_empty() {
        lines.push("  (none)".to_owned());
    }
    for group in &view.groups {
        let visibility = if group.public { "public" } else { "private" };
        let level = group.level.map_or("-", level_name);
        lines.push(format!(
            "  {}  {}  {visibility}  you: {level}  scopes: {}",
            group.id,
            group.name,
            list(&group.scopes)
        ));
        if !group.description.is_empty() {
            lines.push(format!("      {}", group.description));
        }
        for member in group.members.iter().flatten() {
            let (kind, id) = match &member.member {
                Member::Account { id } => ("account", id.clone()),
                Member::Group { id } => ("group", id.to_string()),
            };
            lines.push(format!(
                "      {kind} {id}  {}  {}",
                member.name,
                level_name(member.level)
            ));
        }
    }
    if !view.deliveries.is_empty() {
        lines.push(String::new());
        lines.push("deliveries:".to_owned());
        for delivery in &view.deliveries {
            lines.push(format!(
                "  {}  {}  {}",
                delivery.kind, delivery.to, delivery.status
            ));
        }
    }
    if !view.waiting.is_empty() {
        lines.push(String::new());
        lines.push("waiting:".to_owned());
        for item in &view.waiting {
            lines.push(format!("  {}  {}  {}", item.id, item.missing, item.reason));
        }
    }
    if !view.voided.is_empty() {
        lines.push(String::new());
        lines.push("voided:".to_owned());
        for item in &view.voided {
            lines.push(format!("  {}  {}  {}", item.id, item.removal, item.reason));
        }
    }
    if !view.frozen.is_empty() {
        lines.push(String::new());
        lines.push("frozen:".to_owned());
        for item in &view.frozen {
            lines.push(format!("  {}  {}  {}", item.id, item.proof, item.reason));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_sync::artifact::HomeServer;
    use id_sync::envelope_outbox::{MAX_FINISHED_ENTRIES, Outcome};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn node() -> String {
        iroh::SecretKey::from_bytes(&[7; 32]).public().to_string()
    }

    fn sign(directory: &mut Directory, name: &str) -> (String, String) {
        let (credential, _) = directory.sign_up(name).unwrap();
        let id = directory.account_for(&credential).unwrap();
        (credential, id)
    }

    struct Sample {
        directory: Directory,
        ada: String,
        ada_credential: String,
        bo: String,
        cy: String,
        club: u64,
        open: u64,
    }

    fn sample() -> Sample {
        let mut directory = Directory::new();
        let (ada_credential, ada) = sign(&mut directory, "Ada");
        let (_, bo) = sign(&mut directory, "Bo");
        let (_, cy) = sign(&mut directory, "Cy");
        directory.verify_account(Actor::Server, &ada).unwrap();
        let (club, _) = directory
            .create_group(&ada, "Club", "Members only", WorldScopes::GUEST)
            .unwrap();
        let (open, _) = directory
            .create_group(&ada, "Open", "Anyone may look", WorldScopes::GUEST)
            .unwrap();
        directory
            .set_public(Actor::Account(&ada), open, true)
            .unwrap();
        directory
            .set_member(
                Actor::Account(&ada),
                club,
                Member::Account { id: bo.clone() },
                Some(Level::Read),
            )
            .unwrap();
        directory
            .request_friend(&ada_credential, &cy, "club", 1)
            .unwrap();
        Sample {
            directory,
            ada,
            ada_credential,
            bo,
            cy,
            club,
            open,
        }
    }

    fn view_for(directory: &Directory, viewer: &Viewer) -> DirectoryView {
        view(directory, &Petnames::new(), viewer)
    }

    fn act(
        directory: &mut Directory,
        caller: &Caller,
        action: DirectoryAction,
    ) -> Result<DirectoryOutcome> {
        run(
            directory,
            &mut Petnames::new(),
            &mut DirectoryAuth::default(),
            caller,
            "test-world",
            0,
            action,
        )
    }

    #[test]
    fn a_remote_request_is_queued_for_its_server_and_received_there() {
        let mut home = Directory::new();
        let mut away = Directory::new();
        let (ann_credential, ann) = sign(&mut home, "Ann");
        let (_, bo) = sign(&mut away, "Bo");
        let remote = DirectoryAction::RequestFriend {
            to: bo.clone(),
            remote: Some(RemoteFriend {
                node: node(),
                audience: "lobby".to_owned(),
            }),
        };
        let refused = act(&mut home, &Caller::default(), remote.clone()).unwrap_err();
        assert!(matches!(
            refused.downcast_ref::<Refusal>(),
            Some(Refusal::Unauthenticated(_))
        ));
        let caller = Caller {
            credential: Some(ann_credential),
            ..Caller::default()
        };
        let outbound = act(&mut home, &caller, remote)
            .unwrap()
            .outbound
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(outbound.target, node());
        let Payload::Envelope(envelope) = outbound.payload else {
            panic!("a friend request is sent as an envelope");
        };
        assert_eq!(envelope.audience, "lobby");
        assert_eq!(envelope.to, bo);
        assert!(matches!(
            away.receive(&envelope, "lobby", 0).unwrap(),
            Received::Applied(_)
        ));
        assert_eq!(away.pending_for(&bo).0, vec![ann]);
    }

    #[derive(Debug)]
    struct DenyReceivedEnvelopeBoundary(std::sync::Arc<std::sync::atomic::AtomicUsize>);

    impl EnvelopeBoundaryGate for DenyReceivedEnvelopeBoundary {
        fn check_envelope(
            &self,
            _subject: &str,
            _world: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            id_core::boundary_surfaces::FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            }
        }
    }

    #[derive(Debug)]
    struct AllowReceivedEnvelopeBoundary(std::sync::Arc<std::sync::atomic::AtomicUsize>);

    impl EnvelopeBoundaryGate for AllowReceivedEnvelopeBoundary {
        fn check_envelope(
            &self,
            _subject: &str,
            _world: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            id_core::boundary_surfaces::FrameworkOutcome::Allow
        }
    }

    #[test]
    fn a_received_envelope_rechecks_the_boundary_before_directory_commit() {
        // Oracle: the ingress gate may change after the network adapter's
        // initial check. The actor-side boundary must run again before the
        // directory can retain the envelope.
        let mut sender = Directory::new();
        let (sender_credential, sender_id) = sign(&mut sender, "Ann");
        let mut recipient = Directory::new();
        let (_, recipient_id) = sign(&mut recipient, "Bo");
        let (envelope, _) = sender
            .prepare_request_friend(&sender_credential, &recipient_id, "away", 1)
            .unwrap();
        let before = recipient.pending_for(&recipient_id);
        let mut petnames = Petnames::new();
        let mut auth = DirectoryAuth::default();
        let checks = Arc::new(AtomicUsize::new(0));

        let result = run_with_envelope_boundary_gate(
            &mut recipient,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            "away",
            1,
            DirectoryAction::Receive { envelope },
            Some(&DenyReceivedEnvelopeBoundary(Arc::clone(&checks))),
        );

        assert!(result.is_err(), "the newly denied envelope must not commit");
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        assert_eq!(recipient.pending_for(&recipient_id), before);
        assert!(!recipient.are_friends(&sender_id, &recipient_id));

        let allow_checks = Arc::new(AtomicUsize::new(0));
        let allow = AllowReceivedEnvelopeBoundary(Arc::clone(&allow_checks));
        let valid = sender
            .prepare_request_friend(&sender_credential, &recipient_id, "away", 1)
            .unwrap()
            .0;
        let applied = run_with_envelope_boundary_gate(
            &mut recipient,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            "away",
            1,
            DirectoryAction::Receive {
                envelope: valid.clone(),
            },
            Some(&allow),
        )
        .unwrap();
        assert!(matches!(applied.received, Some(Received::Applied(_))));
        let after_first = recipient.pending_for(&recipient_id);
        assert_eq!(after_first.0, vec![sender_id.clone()]);

        let replay = run_with_envelope_boundary_gate(
            &mut recipient,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            "away",
            1,
            DirectoryAction::Receive {
                envelope: valid.clone(),
            },
            Some(&allow),
        )
        .unwrap();
        assert_eq!(replay.received, Some(Received::Duplicate));
        assert_eq!(recipient.pending_for(&recipient_id), after_first);

        let wrong_tenant = run_with_envelope_boundary_gate(
            &mut recipient,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            "elsewhere",
            1,
            DirectoryAction::Receive {
                envelope: valid.clone(),
            },
            Some(&allow),
        );
        assert!(wrong_tenant.is_err());
        let mut invalid_signature = valid;
        invalid_signature.signature = "not-a-signature".to_owned();
        let invalid = run_with_envelope_boundary_gate(
            &mut recipient,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            "away",
            1,
            DirectoryAction::Receive {
                envelope: invalid_signature,
            },
            Some(&allow),
        );
        assert!(invalid.is_err());
        assert_eq!(recipient.pending_for(&recipient_id), after_first);
        assert_eq!(allow_checks.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn a_queued_remote_request_shows_until_it_is_delivered_or_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut home = Directory::new();
        let mut away = Directory::new();
        let (ann_credential, ann) = sign(&mut home, "Ann");
        let (_, bo) = sign(&mut away, "Bo");
        let caller = Caller {
            credential: Some(ann_credential),
            ..Caller::default()
        };
        let outbound = act(
            &mut home,
            &caller,
            DirectoryAction::RequestFriend {
                to: bo.clone(),
                remote: Some(RemoteFriend {
                    node: node(),
                    audience: "lobby".to_owned(),
                }),
            },
        )
        .unwrap()
        .outbound
        .into_iter()
        .next()
        .unwrap();
        let Payload::Envelope(envelope) = outbound.payload else {
            panic!("a friend request is sent as an envelope");
        };
        let id = envelope.id.clone();
        let mut outbox = Outbox::open(dir.path().join("outbox.jsonl")).unwrap();
        outbox.enqueue(&outbound.target, envelope).unwrap();

        let shown = deliveries(&outbox, &ann);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].to, bo);
        assert_eq!(shown[0].status, "not yet delivered");
        assert_eq!(deliveries(&outbox, &bo), [] as [DeliveryView; 0]);
        assert_eq!(deliveries(&outbox, "anonymous"), [] as [DeliveryView; 0]);

        outbox
            .record(
                &id,
                0,
                id_sync::envelope_outbox::Outcome::Refused("no such account".to_owned()),
            )
            .unwrap();
        assert_eq!(
            deliveries(&outbox, &ann)[0].status,
            "refused: no such account"
        );
    }

    #[test]
    fn deliveries_keeps_the_newest_finished_entries_and_all_pending_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(dir.path().join("outbox.jsonl")).unwrap();
        let total_finished = MAX_FINISHED_ENTRIES + 3;

        for index in 0..total_finished {
            let id = format!("delivery-{index:03}");
            let envelope = Envelope {
                kind: EnvelopeKind::FriendRequest,
                from: "ann".to_owned(),
                to: format!("recipient-{index:03}"),
                audience: "club".to_owned(),
                id: id.clone(),
                request: None,
                at: 0,
                signature: "00".to_owned(),
            };
            outbox.enqueue(&node(), envelope).unwrap();
            outbox.record(&id, 0, Outcome::Delivered).unwrap();
        }

        for id in ["pending-now", "pending-later"] {
            outbox
                .enqueue(
                    &node(),
                    Envelope {
                        kind: EnvelopeKind::FriendRequest,
                        from: "ann".to_owned(),
                        to: id.to_owned(),
                        audience: "club".to_owned(),
                        id: id.to_owned(),
                        request: None,
                        at: 0,
                        signature: "00".to_owned(),
                    },
                )
                .unwrap();
        }
        outbox
            .record("pending-later", 0, Outcome::Retry("down".to_owned()))
            .unwrap();

        let shown = deliveries(&outbox, "admin");
        assert_eq!(shown.len(), MAX_FINISHED_ENTRIES + 2);
        assert_eq!(
            shown
                .iter()
                .filter(|delivery| delivery.status == "delivered")
                .count(),
            MAX_FINISHED_ENTRIES
        );
        assert_eq!(
            shown
                .iter()
                .filter(|delivery| delivery.status == "not yet delivered")
                .count(),
            2
        );
        assert!(!shown.iter().any(|delivery| delivery.to == "recipient-000"));
        assert!(shown.iter().any(|delivery| delivery.to == "pending-now"));
        assert!(shown.iter().any(|delivery| delivery.to == "pending-later"));
    }

    #[test]
    fn the_admin_sees_every_detail_and_member() {
        let s = sample();
        let view = view_for(&s.directory, &Viewer::Admin);
        assert_eq!(view.accounts.len(), 3);
        assert!(view.accounts.iter().all(|a| a.verified.is_some()));
        let ada = view.accounts.iter().find(|a| a.id == s.ada).unwrap();
        assert_eq!(ada.friends.as_deref(), Some(&[][..]));
        assert_eq!(ada.outgoing.as_deref(), Some(&[s.cy.clone()][..]));
        assert_eq!(view.groups.len(), 2);
        let club = view.groups.iter().find(|g| g.id == s.club).unwrap();
        assert_eq!(club.members.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn anonymous_sees_names_and_public_groups_only() {
        let s = sample();
        let view = view_for(&s.directory, &Viewer::Anonymous);
        assert_eq!(view.accounts.len(), 3);
        assert!(view.accounts.iter().all(|a| {
            a.verified.is_none()
                && a.scopes.is_none()
                && a.friends.is_none()
                && a.incoming.is_none()
        }));
        assert_eq!(view.groups.len(), 1);
        assert_eq!(view.groups[0].id, s.open);
        assert!(view.groups[0].members.is_none());
        let text = render_text(&view);
        assert!(!text.contains("Club"));
        assert!(!text.contains("friends:"));
    }

    #[test]
    fn a_member_sees_its_groups_and_members_at_read_but_not_others() {
        let s = sample();
        let view = view_for(&s.directory, &Viewer::Account(s.bo.clone()));
        let club = view.groups.iter().find(|g| g.id == s.club).unwrap();
        assert_eq!(club.level, Some(Level::Read));
        assert_eq!(club.members.as_ref().unwrap().len(), 2);
        let bo = view.accounts.iter().find(|a| a.id == s.bo).unwrap();
        assert_eq!(bo.verified, Some(false));
        assert_eq!(bo.friends.as_deref(), Some(&[][..]));
        let ada = view.accounts.iter().find(|a| a.id == s.ada).unwrap();
        assert!(ada.friends.is_none());
        assert!(ada.verified.is_none());
    }

    #[test]
    fn a_member_can_view_groups_in_a_diamond_nesting() {
        let mut s = sample();
        s.directory
            .set_member(
                Actor::Server,
                s.club,
                Member::Account { id: s.bo.clone() },
                Some(Level::Admin),
            )
            .unwrap();
        let mut layers = vec![vec![s.club]];

        for layer in 0..25 {
            let children = layers.last().unwrap().clone();
            let mut parents = Vec::new();
            for branch in 0..2 {
                let (parent, _) = s
                    .directory
                    .create_group(
                        &s.ada,
                        &format!("View layer {layer} branch {branch}"),
                        "",
                        WorldScopes::GUEST,
                    )
                    .unwrap();
                for child in &children {
                    let held_at = if layer == 0 {
                        if branch == 0 {
                            Level::Read
                        } else {
                            Level::Manage
                        }
                    } else {
                        Level::Write
                    };
                    s.directory
                        .set_member(
                            Actor::Server,
                            parent,
                            Member::Group { id: *child },
                            Some(held_at),
                        )
                        .unwrap();
                }
                parents.push(parent);
            }
            layers.push(parents);
        }

        let root = layers.last().unwrap()[0];
        let view = view_for(&s.directory, &Viewer::Account(s.bo.clone()));
        let root_view = view.groups.iter().find(|group| group.id == root).unwrap();
        assert_eq!(root_view.level, Some(Level::Write));
        assert!(root_view.members.is_some());
    }

    #[test]
    fn an_access_member_sees_the_group_without_its_members() {
        let mut s = sample();
        s.directory
            .set_member(
                Actor::Account(&s.ada),
                s.club,
                Member::Account { id: s.cy.clone() },
                Some(Level::Access),
            )
            .unwrap();
        let view = view_for(&s.directory, &Viewer::Account(s.cy.clone()));
        let club = view.groups.iter().find(|g| g.id == s.club).unwrap();
        assert_eq!(club.level, Some(Level::Access));
        assert!(club.members.is_none());
    }

    #[test]
    fn friend_requests_show_on_both_ends() {
        let s = sample();
        let cy = view_for(&s.directory, &Viewer::Account(s.cy.clone()));
        let cy_details = cy.accounts.iter().find(|a| a.id == s.cy).unwrap();
        assert_eq!(cy_details.incoming.as_deref(), Some(&[s.ada.clone()][..]));
        let ada = view_for(&s.directory, &Viewer::Account(s.ada.clone()));
        let ada_details = ada.accounts.iter().find(|a| a.id == s.ada).unwrap();
        assert_eq!(ada_details.outgoing.as_deref(), Some(&[s.cy.clone()][..]));
    }

    #[test]
    fn sign_up_returns_a_credential_and_the_new_account_view() {
        let mut s = sample();
        let outcome = act(
            &mut s.directory,
            &Caller::default(),
            DirectoryAction::SignUp {
                name: "Dee".to_owned(),
            },
        )
        .unwrap();
        let credential = outcome.credential.clone().unwrap();
        let dee = s.directory.account_for(&credential).unwrap();
        assert_eq!(outcome.view.viewer, dee);
        let details = outcome.view.accounts.iter().find(|a| a.id == dee).unwrap();
        assert_eq!(details.verified, Some(false));
        assert_eq!(outcome.view.accounts.len(), 4);
    }

    #[test]
    fn a_credential_naming_no_account_is_refused_unless_admin() {
        let s = sample();
        let mut auth = DirectoryAuth::default();
        let unknown = Caller::from_secret("acct.nobody.00");
        let refused = Viewer::resolve(&s.directory, &mut auth, &unknown, 0).unwrap_err();
        assert!(matches!(
            refused.downcast_ref::<Refusal>(),
            Some(Refusal::Unauthenticated(_))
        ));
        let admin = Caller {
            admin: true,
            ..unknown
        };
        assert_eq!(
            Viewer::resolve(&s.directory, &mut auth, &admin, 0).unwrap(),
            Viewer::Admin
        );
        assert_eq!(
            Viewer::resolve(
                &s.directory,
                &mut auth,
                &Caller::from_secret(&s.ada_credential),
                0
            )
            .unwrap(),
            Viewer::Account(s.ada.clone())
        );
        assert_eq!(
            Viewer::resolve(&s.directory, &mut auth, &Caller::default(), 0).unwrap(),
            Viewer::Anonymous
        );
    }

    #[test]
    fn a_keyed_account_adds_keys_and_emails_and_signs_in_by_email() {
        let mut s = sample();
        let key =
            id_core::hex::hex_encode(&SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes());
        let signed = Caller {
            key: Some(key.clone()),
            ..Caller::default()
        };
        let mut auth = DirectoryAuth::default();
        let outcome = run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &signed,
            "test-world",
            0,
            DirectoryAction::SignUpKey {
                name: "Kay".to_owned(),
            },
        )
        .unwrap();
        assert!(outcome.credential.is_none() && outcome.session.is_none());
        assert_eq!(outcome.view.viewer, key);

        let signed_in = Caller {
            key: Some(key.clone()),
            ..Caller::default()
        };
        let other =
            id_core::hex::hex_encode(&SigningKey::from_bytes(&[6; 32]).verifying_key().to_bytes());
        let refused = run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &signed_in,
            "test-world",
            0,
            DirectoryAction::AddKey { key: other },
        )
        .unwrap_err();
        assert!(matches!(
            refused.downcast_ref::<Refusal>(),
            Some(Refusal::Forbidden(_))
        ));

        let address = "kay@example.com";
        let asked = run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &signed_in,
            "test-world",
            0,
            DirectoryAction::AddEmail {
                address: address.to_owned(),
            },
        )
        .unwrap();
        let mail = asked.mail.clone().unwrap();
        assert_eq!(mail.to, address);
        let code = mail
            .body
            .split_whitespace()
            .nth(3)
            .unwrap()
            .trim_end_matches('.')
            .to_owned();
        assert!(!format!("{asked:?}").contains(&code));

        run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &signed_in,
            "test-world",
            0,
            DirectoryAction::ConfirmEmail {
                address: address.to_owned(),
                code,
            },
        )
        .unwrap();
        let shown = view(
            &s.directory,
            &Petnames::new(),
            &Viewer::Account(key.clone()),
        );
        let me = shown.accounts.iter().find(|a| a.id == key).unwrap();
        assert_eq!(me.emails.as_deref(), Some(&[address.to_owned()][..]));
        assert_eq!(me.verified, Some(true));

        let sign_in = run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &Caller::default(),
            "test-world",
            0,
            DirectoryAction::SignInEmail {
                address: address.to_owned(),
            },
        )
        .unwrap();
        assert_eq!(sign_in.mail.unwrap().to, address);
        let missing = run(
            &mut s.directory,
            &mut Petnames::new(),
            &mut auth,
            &Caller::default(),
            "test-world",
            0,
            DirectoryAction::SignInEmail {
                address: "nobody@example.com".to_owned(),
            },
        )
        .unwrap();
        assert!(missing.mail.is_none());
    }

    #[test]
    fn only_a_group_admin_makes_a_group_public() {
        let mut s = sample();
        s.directory
            .set_member(
                Actor::Account(&s.ada),
                s.club,
                Member::Account { id: s.bo.clone() },
                Some(Level::Manage),
            )
            .unwrap();
        assert!(
            s.directory
                .set_public(Actor::Account(&s.bo), s.club, true)
                .is_err()
        );
        s.directory
            .set_public(Actor::Account(&s.ada), s.club, true)
            .unwrap();
        let view = view_for(&s.directory, &Viewer::Anonymous);
        let club = view.groups.iter().find(|g| g.id == s.club).unwrap();
        assert!(club.public && club.members.is_none());
    }

    #[test]
    fn json_and_text_name_the_same_accounts_and_groups() {
        let s = sample();
        let viewers = [
            Viewer::Admin,
            Viewer::Anonymous,
            Viewer::Account(s.bo.clone()),
        ];
        for viewer in viewers {
            let shown = view(&s.directory, &Petnames::new(), &viewer);
            let json = serde_json::to_string(&shown).unwrap();
            let text = render_text(&shown);
            for account in &shown.accounts {
                assert!(json.contains(&account.id) && text.contains(&account.id));
                assert!(json.contains(&account.name) && text.contains(&account.name));
            }
            for group in &shown.groups {
                assert!(json.contains(&group.name) && text.contains(&group.name));
            }
        }
    }

    fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn a_typed_line_becomes_the_action_it_names() {
        assert_eq!(parse_line("   ").unwrap(), Line::Blank);
        assert_eq!(parse_line("help").unwrap(), Line::Help);
        assert_eq!(parse_line("quit").unwrap(), Line::Quit);
        assert_eq!(parse_line("exit").unwrap(), Line::Quit);
        assert_eq!(
            parse_line("signup Cy").unwrap(),
            Line::Action(DirectoryAction::SignUp {
                name: "Cy".to_owned()
            })
        );
        assert_eq!(
            parse_line("group new - Club | Members only").unwrap(),
            Line::Action(DirectoryAction::CreateGroup {
                name: "Club".to_owned(),
                description: "Members only".to_owned(),
                scopes: Vec::new(),
            })
        );
        assert_eq!(
            parse_line("group new join,chat Club | Members only").unwrap(),
            Line::Action(DirectoryAction::CreateGroup {
                name: "Club".to_owned(),
                description: "Members only".to_owned(),
                scopes: vec!["join".to_owned(), "chat".to_owned()],
            })
        );
        assert_eq!(
            parse_line("group member 3 account:abc read").unwrap(),
            Line::Action(DirectoryAction::SetMember {
                group: 3,
                member: Member::Account {
                    id: "abc".to_owned()
                },
                level: Some(Level::Read),
            })
        );
        assert_eq!(
            parse_line("group member 3 group:4 none").unwrap(),
            Line::Action(DirectoryAction::SetMember {
                group: 3,
                member: Member::Group { id: 4 },
                level: None,
            })
        );
        assert_eq!(
            parse_line("friend request abc").unwrap(),
            Line::Action(DirectoryAction::RequestFriend {
                to: "abc".to_owned(),
                remote: None,
            })
        );
        assert_eq!(
            parse_line(&format!("friend accept abc at {} for lobby", node())).unwrap(),
            Line::Action(DirectoryAction::AcceptFriend {
                from: "abc".to_owned(),
                remote: Some(RemoteFriend {
                    node: node(),
                    audience: "lobby".to_owned(),
                }),
            })
        );
    }

    #[test]
    fn publish_lines_sign_documents_and_tags() {
        assert_eq!(
            parse_line(r#"publish document application/json {"a": 1}"#).unwrap(),
            Line::Action(DirectoryAction::PublishDocument {
                media_type: "application/json".to_owned(),
                content: serde_json::json!({"a": 1}),
                after: Vec::new(),
            })
        );
        assert_eq!(
            parse_line("publish tag abc author the key with spaces").unwrap(),
            Line::Action(DirectoryAction::PublishTag {
                subject: "abc".to_owned(),
                name: "author".to_owned(),
                value: Some("the key with spaces".to_owned()),
                after: Vec::new(),
            })
        );
        assert_eq!(
            parse_line("publish tag abc verified").unwrap(),
            Line::Action(DirectoryAction::PublishTag {
                subject: "abc".to_owned(),
                name: "verified".to_owned(),
                value: None,
                after: Vec::new(),
            })
        );
    }

    #[test]
    fn a_malformed_line_is_refused_with_its_usage() {
        for line in [
            "bogus",
            "signup",
            "group new",
            "group member 3 account:x wizard",
            "group member 3 pigeon read",
            "friend request",
            "publish",
            "publish document application/json",
            "publish document application/json {not json",
            "publish tag abc",
        ] {
            assert!(parse_line(line).is_err(), "{line:?} should be refused");
        }
    }

    #[test]
    fn a_no_argument_command_refuses_trailing_text() {
        // #1803: trailing text on a no-argument command is refused
        // with its usage, never silently ignored.
        for line in [
            "view junk",
            "session junk",
            "signout junk",
            "help junk",
            "? junk",
            "quit junk",
            "exit junk",
            "signout  two words",
        ] {
            let err = parse_line(line).unwrap_err();
            assert!(
                err.to_string().contains("takes no arguments"),
                "{line:?} refused with its usage, got: {err}"
            );
        }
        // The bare forms keep working exactly as before.
        assert_eq!(parse_line("help").unwrap(), Line::Help);
        assert_eq!(parse_line("?").unwrap(), Line::Help);
        assert_eq!(parse_line("quit").unwrap(), Line::Quit);
        assert_eq!(parse_line("exit").unwrap(), Line::Quit);
        assert_eq!(
            parse_line("view").unwrap(),
            Line::Action(DirectoryAction::View)
        );
        assert_eq!(
            parse_line("session").unwrap(),
            Line::Action(DirectoryAction::OpenSession)
        );
        assert_eq!(
            parse_line("signout").unwrap(),
            Line::Action(DirectoryAction::SignOut)
        );
    }

    #[test]
    fn form_fields_build_the_same_action_as_the_typed_line() {
        assert_eq!(
            action_from_fields(&fields(&[("action", "view")])).unwrap(),
            DirectoryAction::View
        );
        assert_eq!(
            action_from_fields(&fields(&[("action", "sign_up"), ("name", "Cy")])).unwrap(),
            DirectoryAction::SignUp {
                name: "Cy".to_owned()
            }
        );
        assert_eq!(
            action_from_fields(&fields(&[
                ("action", "set_member"),
                ("group", "3"),
                ("member", "account:abc"),
                ("level", ""),
            ]))
            .unwrap(),
            DirectoryAction::SetMember {
                group: 3,
                member: Member::Account {
                    id: "abc".to_owned()
                },
                level: None,
            }
        );
        assert!(action_from_fields(&fields(&[("action", "explode")])).is_err());
        assert!(action_from_fields(&fields(&[("name", "Cy")])).is_err());
    }

    #[test]
    fn form_fields_refuse_a_duplicated_key_in_json_content() {
        let publish = |content: &str| {
            action_from_fields(&fields(&[
                ("action", "publish_document"),
                ("media_type", "application/json"),
                ("content", content),
            ]))
        };
        assert!(publish(r#"{"title":"a"}"#).is_ok());
        // A lenient parse would publish {"title":"b"} (#8794).
        assert!(publish(r#"{"title":"a","title":"b"}"#).is_err());
        assert!(
            action_from_fields(&fields(&[
                ("action", "receive"),
                ("envelope", r#"{"x":1,"x":2}"#)
            ]))
            .is_err()
        );
    }

    fn keyed(directory: &mut Directory, seed: u8, name: &str) -> String {
        let key = id_core::hex::hex_encode(
            &SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .to_bytes(),
        );
        directory.sign_up_keyed(&key, name).unwrap();
        key
    }

    fn as_account(id: &str) -> Caller {
        Caller {
            key: Some(id.to_owned()),
            ..Caller::default()
        }
    }

    fn petname_act(
        directory: &mut Directory,
        petnames: &mut Petnames,
        auth: &mut DirectoryAuth,
        caller: &Caller,
        action: DirectoryAction,
    ) -> Result<DirectoryOutcome> {
        run(directory, petnames, auth, caller, "lobby", 0, action)
    }

    fn shown_petname(outcome: &DirectoryOutcome, id: &str) -> Option<String> {
        outcome
            .view
            .accounts
            .iter()
            .find(|account| account.id == id)
            .and_then(|account| account.petname.clone())
    }

    #[test]
    fn a_petname_is_set_renamed_and_removed_by_its_owner_only() {
        let mut directory = Directory::new();
        let ada = keyed(&mut directory, 1, "Ada");
        let bo = keyed(&mut directory, 2, "Bo");
        let cy = keyed(&mut directory, 3, "Cy");
        let mut petnames = Petnames::new();
        let mut auth = DirectoryAuth::default();
        let me = as_account(&ada);

        petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::SetPetname {
                account: bo.clone(),
                name: "Robert".to_owned(),
            },
        )
        .unwrap();
        let view = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::View,
        )
        .unwrap();
        assert_eq!(shown_petname(&view, &bo).as_deref(), Some("Robert"));
        assert!(render_text(&view.view).contains(&format!("  {bo}  Robert")));
        assert!(render_text(&view.view).contains(&format!("  {cy}  Cy (unverified")));

        let bo_view = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &as_account(&bo),
            DirectoryAction::View,
        )
        .unwrap();
        assert_eq!(shown_petname(&bo_view, &bo), None);
        let anonymous = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            DirectoryAction::View,
        )
        .unwrap();
        assert_eq!(shown_petname(&anonymous, &bo), None);

        petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::RenamePetname {
                account: bo.clone(),
                name: "Bobby".to_owned(),
            },
        )
        .unwrap();
        let renamed = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::View,
        )
        .unwrap();
        assert_eq!(shown_petname(&renamed, &bo).as_deref(), Some("Bobby"));

        petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::RemovePetname {
                account: bo.clone(),
            },
        )
        .unwrap();
        let removed = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::View,
        )
        .unwrap();
        assert_eq!(shown_petname(&removed, &bo), None);
    }

    #[test]
    fn petname_actions_refuse_what_they_must() {
        let mut directory = Directory::new();
        let ada = keyed(&mut directory, 1, "Ada");
        let bo = keyed(&mut directory, 2, "Bo");
        let cy = keyed(&mut directory, 3, "Cy");
        let dee = keyed(&mut directory, 4, "Dee");
        let mut petnames = Petnames::new();
        let mut auth = DirectoryAuth::default();
        let me = as_account(&ada);

        let anonymous = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &Caller::default(),
            DirectoryAction::SetPetname {
                account: bo.clone(),
                name: "Robert".to_owned(),
            },
        )
        .unwrap_err();
        assert!(matches!(
            anonymous.downcast_ref::<Refusal>(),
            Some(Refusal::Unauthenticated(_))
        ));

        let stranger =
            id_core::hex::hex_encode(&SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes());
        let unknown = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::SetPetname {
                account: stranger,
                name: "Nobody".to_owned(),
            },
        )
        .unwrap_err();
        assert!(matches!(
            unknown.downcast_ref::<Refusal>(),
            Some(Refusal::NotFound(_))
        ));

        petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::SetPetname {
                account: bo,
                name: "Robert".to_owned(),
            },
        )
        .unwrap();
        petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::SetPetname {
                account: cy.clone(),
                name: "Carl".to_owned(),
            },
        )
        .unwrap();
        let taken = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::RenamePetname {
                account: cy,
                name: "robert".to_owned(),
            },
        )
        .unwrap_err();
        assert!(matches!(
            taken.downcast_ref::<Refusal>(),
            Some(Refusal::Conflict(_))
        ));

        let missing = petname_act(
            &mut directory,
            &mut petnames,
            &mut auth,
            &me,
            DirectoryAction::RenamePetname {
                account: dee,
                name: "Carol".to_owned(),
            },
        )
        .unwrap_err();
        assert!(matches!(
            missing.downcast_ref::<Refusal>(),
            Some(Refusal::NotFound(_))
        ));
    }

    #[test]
    fn the_explorer_grammar_reads_petname_lines() {
        let bo = "bb".repeat(32);
        let Line::Action(DirectoryAction::SetPetname { account, name }) =
            parse_line(&format!("petname set {bo} Robert Smith")).unwrap()
        else {
            panic!("petname set should read as an action");
        };
        assert_eq!(
            (account.as_str(), name.as_str()),
            (bo.as_str(), "Robert Smith")
        );
        assert!(matches!(
            parse_line(&format!("petname rename {bo} Bobby")).unwrap(),
            Line::Action(DirectoryAction::RenamePetname { .. })
        ));
        assert!(matches!(
            parse_line(&format!("petname remove {bo}")).unwrap(),
            Line::Action(DirectoryAction::RemovePetname { .. })
        ));
        assert!(parse_line("petname set").is_err());
        assert!(parse_line("petname remove").is_err());
        assert!(parse_line("petname forget x").is_err());
    }

    #[test]
    fn only_a_change_for_another_server_needs_an_outbox() {
        let mut directory = Directory::new();
        let (ada_credential, _) = sign(&mut directory, "Ada");
        let (bo_credential, bo) = sign(&mut directory, "Bo");
        let mut auth = DirectoryAuth::default();
        let as_ada = Caller {
            credential: Some(ada_credential.clone()),
            ..Caller::default()
        };
        let home = || HomeServer {
            endpoint: node(),
            world_id: "lobby".to_owned(),
        };
        let remove = DirectoryAction::RemoveFriend { other: bo.clone() };
        let publish = DirectoryAction::PublishTag {
            subject: node(),
            name: "author".to_owned(),
            value: None,
            after: Vec::new(),
        };

        // No home server is declared, so neither a removal nor a publish leaves this server.
        assert!(!remove.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));
        assert!(!publish.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));

        // Bo's home is elsewhere, so ending the friendship must be sent there.
        directory
            .declare_home(&bo_credential, vec![home()])
            .unwrap();
        assert!(remove.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));
        // The removal artifact is signed with the caller's credential, so there is none to send.
        assert!(!remove.queues_for_other_servers(&directory, &mut auth, &Caller::default(), 0));

        // Ada publishes to her own home servers, which she has not declared yet.
        assert!(!publish.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));
        directory
            .declare_home(&ada_credential, vec![home()])
            .unwrap();
        assert!(publish.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));

        // A remote friend request is always sent to its server, and needs the sender's credential.
        let remote_request = DirectoryAction::RequestFriend {
            to: bo.clone(),
            remote: Some(RemoteFriend {
                node: node(),
                audience: "lobby".to_owned(),
            }),
        };
        assert!(remote_request.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));
        assert!(!remote_request.queues_for_other_servers(
            &directory,
            &mut auth,
            &Caller::default(),
            0
        ));
        let local = DirectoryAction::RequestFriend {
            to: bo,
            remote: None,
        };
        assert!(!local.queues_for_other_servers(&directory, &mut auth, &as_ada, 0));
    }

    #[test]
    fn waiting_voided_and_frozen_views_render_and_serialize() {
        let view = DirectoryView {
            viewer: "admin".to_owned(),
            accounts: Vec::new(),
            groups: Vec::new(),
            deliveries: Vec::new(),
            waiting: vec![WaitingView::new("w-1", "dep-1")],
            voided: vec![VoidedView::new("v-1", "rem-1")],
            frozen: vec![FrozenView::new("f-1", 5, "proof-1")],
        };

        let rendered = render_text(&view);
        assert!(rendered.contains("waiting:"));
        assert!(rendered.contains("  w-1  dep-1  waiting: missing dep-1"));
        assert!(rendered.contains("voided:"));
        assert!(rendered.contains("  v-1  rem-1  voided: concurrent with rem-1"));
        assert!(rendered.contains("frozen:"));
        assert!(rendered.contains("  f-1  proof-1  frozen: fork at seq 5"));

        let json = serde_json::to_string(&view).unwrap();
        assert!(json.contains("\"waiting\""));
        assert!(json.contains("\"voided\""));
        assert!(json.contains("\"frozen\""));
        assert!(json.contains("waiting: missing dep-1"));
        assert!(json.contains("voided: concurrent with rem-1"));
        assert!(json.contains("frozen: fork at seq 5"));

        let roundtrip: DirectoryView = serde_json::from_str(&json).unwrap();
        assert_eq!(view, roundtrip);
    }
}
