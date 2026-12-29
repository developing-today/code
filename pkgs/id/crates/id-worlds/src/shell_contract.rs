//! The versioned shell contract (F13.1).
//!
//! Every shell (the SSH terminal, `id world join`, the browser, a native
//! client) speaks the same frame protocol to a world host. The contract is
//! data, [`SHELL_CONTRACT_JSON`] (`contract/shell-contract.v1.json`): each
//! client and server frame with its fields, its class (journaled event,
//! ephemeral context, query, control, admin, delegation) and the session
//! phases it may be sent in. This module reads that file and checks frames and
//! whole session transcripts against it, so a new shell proves conformance by
//! running a check instead of reading host code.
//!
//! The check is strict about what is *sent*: a frame type, field, or phase
//! the contract does not name is a violation, on either side. Shells must
//! still ignore unknown server frames at run time, because later revisions
//! may add them.
//!
//! Layer 2 of the platform (the session protocol); the guest ABI beneath it
//! is F12.7, and transports (iroh, WebSocket, SSH exec) only move these
//! frames.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

/// The contract document, embedded at build time.
pub const SHELL_CONTRACT_JSON: &str = include_str!("../../../contract/shell-contract.v1.json");

/// The contract's wire version; it matches the `/id-world/1` ALPN.
pub const SHELL_CONTRACT_VERSION: u32 = 1;

/// A point in a session's lifecycle; the contract names which client frames
/// each one accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// The session's first frame.
    Opening,
    /// After an opening query frame.
    Query,
    /// During a module upload.
    Install,
    /// After a join.
    Joined,
    /// The host answers once and ends the session; nothing more may be sent.
    Closed,
}

impl Phase {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Query => "query",
            Self::Install => "install",
            Self::Joined => "joined",
            Self::Closed => "closed",
        }
    }
}

/// Which side sent a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The shell.
    Client,
    /// The world host.
    Server,
}

/// How a client frame relates to the journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameClass {
    /// Becomes one committed, journaled world event.
    Event,
    /// Mutates the world's bounded content-addressed blob store; journaled but not event-projected.
    Blob,
    /// Connection-local presentation context; never journaled.
    Ephemeral,
    /// Read-only; never journaled.
    Query,
    /// Session lifecycle; never journaled itself.
    Control,
    /// Authority-bearing configuration; may write a journal entry.
    Admin,
    /// Mints a narrower capability; may write a journal entry.
    Delegation,
    /// A server frame carrying committed, projected world state.
    Durable,
    /// A server frame answering a request.
    Reply,
}

/// The JSON type of one field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum FieldType {
    /// A JSON string.
    #[serde(rename = "string")]
    String,
    /// A string of an even number of hex digits.
    #[serde(rename = "hex")]
    Hex,
    /// A JSON boolean.
    #[serde(rename = "bool")]
    Bool,
    /// An integer in `0..=u16::MAX`.
    #[serde(rename = "u16")]
    U16,
    /// An integer in `0..=u32::MAX`.
    #[serde(rename = "u32")]
    U32,
    /// A non-negative integer.
    #[serde(rename = "u64")]
    U64,
    /// A signed integer (e.g. a scroll delta, which may be negative).
    #[serde(rename = "i64")]
    I64,
    /// An array of strings.
    #[serde(rename = "string[]")]
    StringArray,
    /// Any JSON array.
    #[serde(rename = "array")]
    Array,
    /// Any JSON object.
    #[serde(rename = "object")]
    Object,
}

/// One field of a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its JSON type.
    pub kind: FieldType,
    /// Whether it may be absent.
    pub optional: bool,
    /// Whether an optional field may also be `null`.
    pub nullable: bool,
    /// Smallest allowed integer.
    pub min: Option<u64>,
    /// Largest allowed integer.
    pub max: Option<u64>,
    /// Longest allowed string, in UTF-8 bytes.
    pub max_bytes: Option<usize>,
    /// The only allowed string values.
    pub allowed: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawField {
    Short(String),
    Full {
        #[serde(rename = "type")]
        kind: FieldType,
        #[serde(default)]
        optional: bool,
        nullable: Option<bool>,
        min: Option<u64>,
        max: Option<u64>,
        max_bytes: Option<usize>,
        #[serde(rename = "enum")]
        allowed: Option<Vec<String>>,
    },
}

impl TryFrom<RawField> for Field {
    type Error = String;

    fn try_from(raw: RawField) -> Result<Self, String> {
        match raw {
            RawField::Short(text) => {
                let (name, optional) = text
                    .strip_suffix('?')
                    .map_or((text.as_str(), false), |name| (name, true));
                let kind = serde_json::from_value(Value::from(name))
                    .map_err(|_| format!("unknown field type `{name}`"))?;
                Ok(Self {
                    kind,
                    optional,
                    nullable: optional,
                    min: None,
                    max: None,
                    max_bytes: None,
                    allowed: None,
                })
            }
            RawField::Full {
                kind,
                optional,
                nullable,
                min,
                max,
                max_bytes,
                allowed,
            } => Ok(Self {
                kind,
                optional,
                nullable: nullable.unwrap_or(optional),
                min,
                max,
                max_bytes,
                allowed,
            }),
        }
    }
}

/// One frame type.
#[derive(Clone, Debug)]
pub struct FrameSpec {
    /// How it relates to the journal.
    pub class: FrameClass,
    /// Phases a client may send it in (empty for server frames).
    pub phases: Vec<Phase>,
    /// The phase an opening frame of this type moves the session to.
    pub opens: Option<Phase>,
    /// Keys that may not appear anywhere in the frame.
    pub forbidden_keys: Vec<String>,
    /// Its fields, by name.
    pub fields: BTreeMap<String, Field>,
}

#[derive(Deserialize)]
struct RawFrame {
    class: FrameClass,
    #[serde(default)]
    phases: Vec<Phase>,
    opens: Option<Phase>,
    #[serde(default)]
    forbidden_keys: Vec<String>,
    fields: BTreeMap<String, RawField>,
}

#[derive(Deserialize)]
struct RawProjection {
    redacted_keys: Vec<String>,
}

#[derive(Deserialize)]
struct RawContract {
    contract: String,
    version: u32,
    revision: u32,
    max_frame_bytes: usize,
    routing_fields: Vec<String>,
    transports: BTreeMap<String, Value>,
    client_frames: BTreeMap<String, RawFrame>,
    server_frames: BTreeMap<String, RawFrame>,
    projection: RawProjection,
}

/// The parsed shell contract.
#[derive(Clone, Debug)]
pub struct ShellContract {
    /// Contract name (`id-shell`).
    pub name: String,
    /// Wire version.
    pub version: u32,
    /// Additive revision within the version.
    pub revision: u32,
    /// Largest frame either side may send.
    pub max_frame_bytes: usize,
    /// Fields any client frame may carry for routing (`world`).
    pub routing_fields: Vec<String>,
    /// Transport envelopes, by name.
    pub transports: BTreeMap<String, Value>,
    /// Frames a shell may send.
    pub client_frames: BTreeMap<String, FrameSpec>,
    /// Frames a host may send.
    pub server_frames: BTreeMap<String, FrameSpec>,
    /// Keys the client projection redacts to zero in every server frame.
    pub redacted_keys: Vec<String>,
}

fn frames(raw: BTreeMap<String, RawFrame>) -> Result<BTreeMap<String, FrameSpec>, String> {
    raw.into_iter()
        .map(|(name, frame)| {
            let fields = frame
                .fields
                .into_iter()
                .map(|(field, raw)| {
                    Field::try_from(raw)
                        .map(|spec| (field.clone(), spec))
                        .map_err(|error| format!("{name}.{field}: {error}"))
                })
                .collect::<Result<_, _>>()?;
            Ok((
                name,
                FrameSpec {
                    class: frame.class,
                    phases: frame.phases,
                    opens: frame.opens,
                    forbidden_keys: frame.forbidden_keys,
                    fields,
                },
            ))
        })
        .collect()
}

impl ShellContract {
    /// Parse a contract document.
    ///
    /// # Errors
    ///
    /// Fails if the document is not a valid contract.
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawContract =
            id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
                .map_err(|error| error.to_string())?;
        Ok(Self {
            name: raw.contract,
            version: raw.version,
            revision: raw.revision,
            max_frame_bytes: raw.max_frame_bytes,
            routing_fields: raw.routing_fields,
            transports: raw.transports,
            client_frames: frames(raw.client_frames)?,
            server_frames: frames(raw.server_frames)?,
            redacted_keys: raw.projection.redacted_keys,
        })
    }

    /// The embedded version 1 contract.
    ///
    /// # Errors
    ///
    /// Fails only if the embedded document is broken, which its tests rule out.
    pub fn embedded() -> Result<&'static Self, String> {
        static CONTRACT: OnceLock<Result<ShellContract, String>> = OnceLock::new();
        CONTRACT
            .get_or_init(|| Self::parse(SHELL_CONTRACT_JSON))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Check one client frame sent in `phase`, returning its type.
    ///
    /// # Errors
    ///
    /// Returns what the frame got wrong.
    pub fn check_client_frame<'v>(
        &self,
        frame: &'v Value,
        phase: Phase,
    ) -> Result<&'v str, String> {
        let (kind, spec) = self.lookup(frame, &self.client_frames, "client")?;
        if !spec.phases.contains(&phase) {
            return Err(format!(
                "`{kind}` may not be sent in the {} phase",
                phase.as_str()
            ));
        }
        for key in &spec.forbidden_keys {
            if names_key(frame, key) {
                return Err(format!("`{kind}` may not carry `{key}` anywhere"));
            }
        }
        check_fields(kind, frame, spec, &self.routing_fields)?;
        Ok(kind)
    }

    /// Check one server frame, returning its type.
    ///
    /// # Errors
    ///
    /// Returns what the frame got wrong, including a leaked seed.
    pub fn check_server_frame<'v>(&self, frame: &'v Value) -> Result<&'v str, String> {
        let (kind, spec) = self.lookup(frame, &self.server_frames, "server")?;
        check_fields(kind, frame, spec, &[])?;
        for key in &self.redacted_keys {
            if let Some(value) = nonzero_key(frame, key) {
                return Err(format!(
                    "`{kind}` leaks `{key}` ({value}) past the client projection"
                ));
            }
        }
        Ok(kind)
    }

    fn lookup<'v, 's>(
        &self,
        frame: &'v Value,
        table: &'s BTreeMap<String, FrameSpec>,
        side: &str,
    ) -> Result<(&'v str, &'s FrameSpec), String> {
        let encoded = frame.to_string().len();
        if encoded > self.max_frame_bytes {
            return Err(format!(
                "frame of {encoded} bytes exceeds {}",
                self.max_frame_bytes
            ));
        }
        let Some(object) = frame.as_object() else {
            return Err("a frame must be a JSON object".to_owned());
        };
        let Some(kind) = object.get("type").and_then(Value::as_str) else {
            return Err("a frame needs a string `type`".to_owned());
        };
        let spec = table
            .get(kind)
            .ok_or_else(|| format!("`{kind}` is not a {side} frame in the contract"))?;
        Ok((kind, spec))
    }
}

fn check_fields(
    kind: &str,
    frame: &Value,
    spec: &FrameSpec,
    routing: &[String],
) -> Result<(), String> {
    let Some(object) = frame.as_object() else {
        return Err("a frame must be a JSON object".to_owned());
    };
    for (key, value) in object {
        if key == "type" {
            continue;
        }
        if routing.iter().any(|name| name == key) {
            if !(value.is_null() || value.is_string()) {
                return Err(format!("routing field `{key}` must be a string"));
            }
            continue;
        }
        if !spec.fields.contains_key(key) {
            return Err(format!("`{kind}` has no field `{key}`"));
        }
    }
    for (name, field) in &spec.fields {
        match object.get(name) {
            None if field.optional => {}
            Some(Value::Null) if field.nullable => {}
            None | Some(Value::Null) => {
                return Err(format!("`{kind}` needs field `{name}`"));
            }
            Some(value) => {
                check_value(field, value).map_err(|error| format!("`{kind}.{name}` {error}"))?
            }
        }
    }
    Ok(())
}

fn check_value(field: &Field, value: &Value) -> Result<(), String> {
    if field.kind == FieldType::I64 {
        return if value.as_i64().is_some() {
            Ok(())
        } else {
            Err("must be an integer".to_owned())
        };
    }
    let integer_max = match field.kind {
        FieldType::U16 => Some(u64::from(u16::MAX)),
        FieldType::U32 => Some(u64::from(u32::MAX)),
        FieldType::U64 => Some(u64::MAX),
        _ => None,
    };
    if let Some(type_max) = integer_max {
        let Some(number) = value.as_u64() else {
            return Err("must be a non-negative integer".to_owned());
        };
        let max = field.max.unwrap_or(type_max).min(type_max);
        let min = field.min.unwrap_or(0);
        if number < min || number > max {
            return Err(format!("must be in {min}..={max}, got {number}"));
        }
        return Ok(());
    }
    match field.kind {
        FieldType::String | FieldType::Hex => {
            let Some(text) = value.as_str() else {
                return Err("must be a string".to_owned());
            };
            if field.kind == FieldType::Hex
                && (!text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err("must be an even number of hex digits".to_owned());
            }
            if let Some(max) = field.max_bytes.filter(|max| text.len() > *max) {
                return Err(format!("is {} bytes, more than {max}", text.len()));
            }
            if let Some(allowed) = field
                .allowed
                .as_ref()
                .filter(|allowed| !allowed.iter().any(|word| word == text))
            {
                return Err(format!("must be one of {}", allowed.join(", ")));
            }
            Ok(())
        }
        FieldType::Bool if value.is_boolean() => Ok(()),
        FieldType::Bool => Err("must be a boolean".to_owned()),
        FieldType::StringArray => match value.as_array() {
            Some(items) if items.iter().all(Value::is_string) => Ok(()),
            _ => Err("must be an array of strings".to_owned()),
        },
        FieldType::Array if value.is_array() => Ok(()),
        FieldType::Array => Err("must be an array".to_owned()),
        FieldType::Object if value.is_object() => Ok(()),
        FieldType::Object => Err("must be an object".to_owned()),
        FieldType::U16 | FieldType::U32 | FieldType::U64 | FieldType::I64 => Ok(()),
    }
}

fn names_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(name, inner)| name == key || names_key(inner, key)),
        Value::Array(items) => items.iter().any(|item| names_key(item, key)),
        _ => false,
    }
}

/// The first value of `key`, anywhere in `value`, that is not zero.
fn nonzero_key<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(map) => map.iter().find_map(|(name, inner)| {
            if name == key && inner.as_u64() != Some(0) && !inner.is_null() {
                Some(inner)
            } else {
                nonzero_key(inner, key)
            }
        }),
        Value::Array(items) => items.iter().find_map(|item| nonzero_key(item, key)),
        _ => None,
    }
}

/// One contract violation in a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Zero-based position of the frame in the transcript.
    pub index: usize,
    /// Who sent it.
    pub side: Side,
    /// What was wrong.
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = match self.side {
            Side::Client => "client",
            Side::Server => "server",
        };
        write!(f, "frame {} ({side}): {}", self.index, self.message)
    }
}

/// Checks one session's frames in order, following its phase.
#[derive(Debug)]
pub struct Conformance<'c> {
    contract: &'c ShellContract,
    phase: Phase,
    /// Where the session returns when the current upload ends: a
    /// pre-join upload closes the session, a joined builder's upload
    /// returns to `Joined` (design #835 phase 3).
    install_return: Phase,
    index: usize,
    violations: Vec<Violation>,
}

impl<'c> Conformance<'c> {
    /// Start checking a new session.
    #[must_use]
    pub const fn new(contract: &'c ShellContract) -> Self {
        Self {
            contract,
            phase: Phase::Opening,
            install_return: Phase::Closed,
            index: 0,
            violations: Vec::new(),
        }
    }

    /// The session's current phase.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// Record a frame the shell sent.
    pub fn client(&mut self, frame: &Value) {
        if self.phase == Phase::Closed {
            self.violate(
                Side::Client,
                "the host already ended this session".to_owned(),
            );
        } else {
            match self.contract.check_client_frame(frame, self.phase) {
                Ok(kind) => {
                    let opens = self
                        .contract
                        .client_frames
                        .get(kind)
                        .and_then(|spec| spec.opens);
                    if opens == Some(Phase::Install) {
                        self.install_return = match self.phase {
                            Phase::Joined => Phase::Joined,
                            _ => Phase::Closed,
                        };
                    }
                    self.phase = match (self.phase, kind) {
                        (Phase::Opening, _) => opens.unwrap_or(Phase::Closed),
                        (Phase::Query, "join") => Phase::Joined,
                        (Phase::Install, "install_end") => self.install_return,
                        (Phase::Joined, _) if opens == Some(Phase::Install) => Phase::Install,
                        (phase, _) => phase,
                    };
                }
                Err(message) => self.violate(Side::Client, message),
            }
        }
        self.index = self.index.saturating_add(1);
    }

    /// Record a frame the host sent.
    pub fn server(&mut self, frame: &Value) {
        if let Err(message) = self.contract.check_server_frame(frame) {
            self.violate(Side::Server, message);
        }
        // Before a join, an error ends the session; during an upload
        // it returns to wherever that upload returns — a refused
        // joined upload leaves the session joined.
        if frame.get("type").and_then(Value::as_str) == Some("error") {
            match self.phase {
                Phase::Opening | Phase::Query => self.phase = Phase::Closed,
                Phase::Install => self.phase = self.install_return,
                Phase::Joined | Phase::Closed => {}
            }
        }
        self.index = self.index.saturating_add(1);
    }

    fn violate(&mut self, side: Side, message: String) {
        self.violations.push(Violation {
            index: self.index,
            side,
            message,
        });
    }

    /// Every violation so far.
    #[must_use]
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// Finish, returning every violation.
    #[must_use]
    pub fn finish(self) -> Vec<Violation> {
        self.violations
    }
}

/// One line of a recorded transcript: `{"from": "client"|"server", "frame": {...}}`.
#[derive(Debug, Deserialize)]
pub struct TranscriptLine {
    /// Who sent the frame.
    pub from: Side,
    /// The frame.
    pub frame: Value,
}

/// Check a JSON-lines transcript of one session.
///
/// # Errors
///
/// Fails if a line is not a transcript entry; contract violations are
/// returned, not errors.
pub fn check_transcript(contract: &ShellContract, text: &str) -> anyhow::Result<Vec<Violation>> {
    let mut check = Conformance::new(contract);
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let entry: TranscriptLine =
            id_core::json_unique::from_slice_without_duplicate_keys(line.as_bytes()).map_err(
                |error| anyhow::anyhow!("transcript line {}: {error}", number.saturating_add(1)),
            )?;
        match entry.from {
            Side::Client => check.client(&entry.frame),
            Side::Server => check.server(&entry.frame),
        }
    }
    Ok(check.finish())
}

/// The smallest frame of `kind` the contract accepts: every required field
/// with a valid value, `capability` fields set to `capability`.
#[cfg(test)]
pub(crate) fn sample_client_frame(contract: &ShellContract, kind: &str, capability: &str) -> Value {
    let mut frame = serde_json::Map::new();
    frame.insert("type".to_owned(), Value::from(kind));
    for (name, field) in contract
        .client_frames
        .get(kind)
        .map(|spec| &spec.fields)
        .into_iter()
        .flatten()
        .filter(|(_, field)| !field.optional)
    {
        let value = match field.kind {
            FieldType::String if name == "capability" => Value::from(capability),
            FieldType::String => field
                .allowed
                .as_ref()
                .and_then(|allowed| allowed.first())
                .map_or_else(|| Value::from("x"), |word| Value::from(word.as_str())),
            FieldType::Hex => Value::from("00"),
            FieldType::Bool => Value::from(false),
            FieldType::U16 | FieldType::U32 | FieldType::U64 => Value::from(field.min.unwrap_or(1)),
            FieldType::I64 => Value::from(1_i64),
            FieldType::StringArray | FieldType::Array => Value::Array(Vec::new()),
            FieldType::Object => Value::Object(serde_json::Map::new()),
        };
        frame.insert(name.clone(), value);
    }
    Value::Object(frame)
}

/// The suite manifest document, embedded at build time.
pub const SHELL_SUITE_JSON: &str = include_str!("../../../contract/shell-suite.v1.json");

/// One shell's capability statement against the contract: the client
/// frames it sends, the server frames it presents, the capability
/// providers it declares (v1 declarations ride the F12.4 registry out
/// of band; the statement names them so the suite can see them), and
/// the client frames its required workflow must exercise. A shell
/// that cannot state its capabilities in these terms is not a v1
/// shell (design #6296, "The one gate").
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CapabilityStatement {
    /// Client frame kinds the shell may send.
    pub sends: BTreeSet<String>,
    /// Server frame kinds the shell presents.
    pub presents: BTreeSet<String>,
    /// Declared capability providers, by registry name.
    #[serde(default)]
    pub providers: Vec<String>,
    /// Client frame kinds the shell's required workflow must
    /// exercise; a recorded session that never sends one is a thin
    /// transcript, not a pass (review finding, PR #8243).
    pub workflow: Vec<String>,
}

/// One shell's entry in the suite manifest.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SuiteShell {
    /// The shell's name (`terminal`, `browser`, `native`, `hardware`,
    /// `tui`).
    pub name: String,
    /// Its capability statement; a shell without one fails the suite.
    pub statement: Option<CapabilityStatement>,
    /// Its recorded session, as a path relative to the manifest;
    /// `None` while the shell's own slice has not recorded one yet.
    pub session: Option<String>,
}

/// The parsed suite manifest (`contract/shell-suite.v1.json`): every
/// shell on the v1 contract (the v1 shells and, from shells v2, the
/// TUI), its capability statement, and its recorded session. The
/// suite is the product (core topic #6279): slices add their shell's
/// session path here and the whole suite gates on it, with no code
/// change.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ShellSuite {
    /// Manifest kind (`shell-suite`).
    pub suite: String,
    /// Manifest version.
    pub version: u32,
    /// The shells, in presentation order.
    pub shells: Vec<SuiteShell>,
}

/// Strict external-author manifest for the public conformance profile.
///
/// The legacy `shell-suite` document remains intentionally permissive for
/// first-party fixtures. Public authors opt into this profile explicitly;
/// every object rejects unknown fields so misspelled or unsupported claims
/// cannot silently become a pass.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicShellSuite {
    /// Public profile identifier (`id-shell-conformance-suite`).
    pub suite: String,
    /// Profile schema version.
    pub version: u32,
    /// Exact embedded contract pin used by this runner.
    pub contract: PublicContractPin,
    /// Independent workflow expectations. The CLI hashes this exact file into
    /// its report and labels every referenced behavior unverified.
    #[serde(default)]
    pub workflow_evidence: Option<String>,
    /// External shells to assess.
    pub shells: Vec<PublicSuiteShell>,
}

/// Independent behavioral expectations referenced by a public suite. The
/// transcript checker records but does not execute or certify these cases.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicWorkflowEvidence {
    /// Evidence document kind.
    pub schema: String,
    /// Evidence document schema version.
    pub version: u32,
    /// Oracle description.
    pub oracle: String,
    /// Independently specified expected behaviors.
    pub cases: Vec<PublicWorkflowEvidenceCase>,
}

/// One expected behavior and its independent source references.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicWorkflowEvidenceCase {
    /// Stable behavior identifier.
    pub id: String,
    /// Expected observable outcomes.
    pub expected: Vec<String>,
    /// Test or source references that define the behavioral oracle.
    pub evidence: Vec<String>,
}

impl PublicWorkflowEvidence {
    /// Parse and validate a workflow evidence document.
    pub fn parse(text: &str) -> Result<Self, String> {
        let evidence: Self =
            id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
                .map_err(|error| error.to_string())?;
        if evidence.schema != "id-shell-workflow-evidence" || evidence.version != 1 {
            return Err("unsupported public workflow evidence schema or version".to_owned());
        }
        if evidence.oracle.trim().is_empty() || evidence.cases.is_empty() {
            return Err("workflow evidence requires an oracle and at least one case".to_owned());
        }
        let mut ids = BTreeSet::new();
        for case in &evidence.cases {
            if case.id.trim().is_empty()
                || case.expected.is_empty()
                || case.expected.iter().any(|item| item.trim().is_empty())
                || case.evidence.is_empty()
                || case.evidence.iter().any(|item| item.trim().is_empty())
                || !ids.insert(case.id.as_str())
            {
                return Err(
                    "workflow evidence cases need unique ids, expectations, and references"
                        .to_owned(),
                );
            }
        }
        Ok(evidence)
    }
}

/// Contract version, revision and content digest asserted by an external kit.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicContractPin {
    /// Contract wire version.
    pub version: u32,
    /// Additive contract revision.
    pub revision: u32,
    /// BLAKE3 digest in `blake3:<hex>` form.
    pub digest: String,
}

/// One strict public shell entry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicSuiteShell {
    /// Stable external shell name.
    pub name: String,
    /// Published artifact identity and digest.
    pub artifact: PublicShellArtifact,
    /// Target triple the artifact claims to support.
    pub target: String,
    /// Capability statement assessed against the pinned contract.
    pub statement: PublicCapabilityStatement,
    /// Explicitly unclaimed areas of the shell.
    #[serde(default)]
    pub exclusions: Vec<String>,
    /// Transcript path relative to the manifest, when recorded.
    #[serde(deserialize_with = "deserialize_required_option")]
    pub session: Option<String>,
}

/// Identity of an externally published shell artifact.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicShellArtifact {
    /// Artifact name.
    pub name: String,
    /// Publisher-assigned artifact version.
    pub version: String,
    /// BLAKE3 digest in `blake3:<hex>` form.
    pub digest: String,
}

/// Public profile capability statement with a closed field set.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicCapabilityStatement {
    /// Client frames the shell may send.
    pub sends: BTreeSet<String>,
    /// Server frames the shell presents.
    pub presents: BTreeSet<String>,
    /// Providers declared by the shell.
    #[serde(default)]
    pub providers: Vec<String>,
    /// Client frames its submitted workflow must exercise.
    pub workflow: Vec<String>,
}

fn deserialize_required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

impl PublicShellSuite {
    /// Parse the strict external profile and bind it to the runner's embedded
    /// contract. A manifest cannot select or substitute another contract.
    pub fn parse(text: &str, contract: &ShellContract) -> Result<Self, String> {
        let suite: Self = id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
            .map_err(|error| error.to_string())?;
        if suite.suite != "id-shell-conformance-suite" {
            return Err(format!(
                "not a public shell conformance suite: {:?}",
                suite.suite
            ));
        }
        if suite.version != 1 {
            return Err(format!(
                "unsupported public shell suite version {}",
                suite.version
            ));
        }
        if !matches!(suite.workflow_evidence.as_deref(), Some(path) if !path.is_empty()) {
            return Err("public shell suite requires workflow_evidence".to_owned());
        }
        let expected_digest = blake3::hash(SHELL_CONTRACT_JSON.as_bytes())
            .to_hex()
            .to_string();
        if suite.contract.version != contract.version
            || suite.contract.revision != contract.revision
            || suite.contract.digest != format!("blake3:{expected_digest}")
        {
            return Err(format!(
                "public suite contract pin does not match embedded contract v{}.{} (blake3:{expected_digest})",
                contract.version, contract.revision
            ));
        }
        for shell in &suite.shells {
            if shell.name.trim().is_empty()
                || shell.artifact.name.trim().is_empty()
                || shell.artifact.version.trim().is_empty()
                || shell.target.trim().is_empty()
            {
                return Err(
                    "public shell name, artifact identity, version, and target must be non-empty"
                        .to_owned(),
                );
            }
            for digest in [&shell.artifact.digest] {
                if !is_blake3_digest(digest) {
                    return Err(format!(
                        "shell `{}` artifact digest must use blake3:<64 lowercase hex digits>",
                        shell.name
                    ));
                }
            }
            for provider in &shell.statement.providers {
                if crate::world_caps::PROVIDER_REGISTRY.get(provider).is_none() {
                    return Err(format!(
                        "shell `{}` declares unknown provider `{provider}`",
                        shell.name
                    ));
                }
            }
        }
        Ok(suite)
    }

    /// Adapt this strict profile to the existing shared transcript checker.
    pub fn as_shell_suite(&self) -> ShellSuite {
        ShellSuite {
            suite: "shell-suite".to_owned(),
            version: 1,
            shells: self
                .shells
                .iter()
                .map(|shell| SuiteShell {
                    name: shell.name.clone(),
                    statement: Some(CapabilityStatement {
                        sends: shell.statement.sends.clone(),
                        presents: shell.statement.presents.clone(),
                        providers: shell.statement.providers.clone(),
                        workflow: shell.statement.workflow.clone(),
                    }),
                    session: shell.session.clone(),
                })
                .collect(),
        }
    }
}

fn is_blake3_digest(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("blake3:") else {
        return false;
    };
    hex.len() == 64
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

impl ShellSuite {
    /// Parse a suite manifest document.
    ///
    /// # Errors
    ///
    /// Fails if the document is not a valid suite manifest.
    pub fn parse(text: &str) -> Result<Self, String> {
        let suite: Self = id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
            .map_err(|error| error.to_string())?;
        if suite.suite != "shell-suite" {
            return Err(format!("not a shell suite manifest: {:?}", suite.suite));
        }
        if suite.version != 1 {
            return Err(format!("unsupported shell suite version {}", suite.version));
        }
        Ok(suite)
    }

    /// The embedded version 1 suite manifest.
    ///
    /// # Errors
    ///
    /// Fails only if the embedded document is broken, which its tests rule out.
    pub fn embedded() -> Result<&'static Self, String> {
        static SUITE: OnceLock<Result<ShellSuite, String>> = OnceLock::new();
        SUITE
            .get_or_init(|| Self::parse(SHELL_SUITE_JSON))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// Where one shell's recorded session comes from, resolved by the
/// caller (the library does no IO).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionSource<'a> {
    /// The shell has no recorded session yet; it is reported as
    /// unrecorded, never silently skipped.
    Unrecorded,
    /// The recorded session's transcript text.
    Recorded(&'a str),
    /// The manifest names a session that could not be read; the
    /// string says why.
    Unreadable(&'a str),
}

/// One shell to run through the suite, with its session resolved.
#[derive(Clone, Copy, Debug)]
pub struct SuiteEntry<'a> {
    /// The shell's name.
    pub name: &'a str,
    /// Its capability statement, if it has one.
    pub statement: Option<&'a CapabilityStatement>,
    /// Its recorded session.
    pub session: SessionSource<'a>,
}

/// The suite's verdict for one shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellVerdict {
    /// The shell's name.
    pub name: String,
    /// Whether a recorded session was checked.
    pub recorded: bool,
    /// Frames in the recorded session (0 when unrecorded/unreadable).
    pub frames: usize,
    /// Every way the shell failed; empty is a pass.
    pub failures: Vec<String>,
}

impl ShellVerdict {
    /// Whether the shell passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Run the conformance suite: for every shell, validate its
/// capability statement against the contract, run its recorded
/// session through the F13.1 conformance check, and verify the
/// session stays inside the statement and exercises the workflow
/// the statement requires. Failures are per-shell and named, so one
/// command reports every shell at once.
#[must_use]
pub fn check_suite(contract: &ShellContract, entries: &[SuiteEntry<'_>]) -> Vec<ShellVerdict> {
    let mut seen = BTreeSet::new();
    entries
        .iter()
        .map(|entry| check_suite_shell(contract, entry, &mut seen))
        .collect()
}

fn check_suite_shell(
    contract: &ShellContract,
    entry: &SuiteEntry<'_>,
    seen: &mut BTreeSet<String>,
) -> ShellVerdict {
    let mut failures = Vec::new();
    if !seen.insert(entry.name.to_owned()) {
        failures.push(format!("duplicate suite entry for shell `{}`", entry.name));
    }
    let statement = entry.statement;
    match statement {
        None => failures.push("shell has no capability statement".to_owned()),
        Some(statement) => {
            if statement.sends.is_empty() {
                failures.push("capability statement declares no client frames it sends".to_owned());
            }
            if statement.presents.is_empty() {
                failures
                    .push("capability statement declares no server frames it presents".to_owned());
            }
            for kind in &statement.sends {
                if !contract.client_frames.contains_key(kind) {
                    failures.push(format!(
                        "capability statement claims client frame `{kind}`, which shell \
                         contract v{}.{} does not name",
                        contract.version, contract.revision
                    ));
                }
            }
            for kind in &statement.presents {
                if !contract.server_frames.contains_key(kind) {
                    failures.push(format!(
                        "capability statement claims server frame `{kind}`, which shell \
                         contract v{}.{} does not name",
                        contract.version, contract.revision
                    ));
                }
            }
            if statement.workflow.is_empty() {
                failures.push("capability statement declares no workflow frames".to_owned());
            }
            for kind in &statement.workflow {
                if !statement.sends.contains(kind) {
                    failures.push(format!(
                        "workflow frame `{kind}` is not one of the client frames the \
                         capability statement says the shell sends"
                    ));
                }
            }
        }
    }

    let (recorded, frames) = match entry.session {
        SessionSource::Unrecorded => (false, 0),
        SessionSource::Unreadable(why) => {
            failures.push(format!("recorded session could not be read: {why}"));
            (true, 0)
        }
        SessionSource::Recorded(text) => {
            let mut check = Conformance::new(contract);
            let mut client_kinds = BTreeSet::new();
            let mut frames = 0_usize;
            let mut unreadable_line = None;
            for (number, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let parsed: Result<TranscriptLine, _> =
                    id_core::json_unique::from_slice_without_duplicate_keys(line.as_bytes());
                match parsed {
                    Ok(line_entry) => {
                        frames += 1;
                        match line_entry.from {
                            Side::Client => {
                                if let Some(kind) =
                                    line_entry.frame.get("type").and_then(Value::as_str)
                                {
                                    client_kinds.insert(kind.to_owned());
                                }
                                check.client(&line_entry.frame);
                            }
                            Side::Server => check.server(&line_entry.frame),
                        }
                    }
                    Err(error) => {
                        unreadable_line = Some(format!("transcript line {}: {error}", number + 1));
                        break;
                    }
                }
            }
            if let Some(message) = unreadable_line {
                failures.push(message);
            } else {
                failures.extend(check.finish().iter().map(ToString::to_string));
                if let Some(statement) = statement {
                    let undeclared: Vec<&String> =
                        client_kinds.difference(&statement.sends).collect();
                    if !undeclared.is_empty() {
                        failures.push(format!(
                            "recorded session sends client frame(s) outside its capability \
                             statement: {}",
                            undeclared
                                .iter()
                                .map(|kind| kind.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    let unexercised: Vec<&String> = statement
                        .workflow
                        .iter()
                        .filter(|kind| !client_kinds.contains(*kind))
                        .collect();
                    if !unexercised.is_empty() {
                        failures.push(format!(
                            "recorded session never exercises workflow frame(s) its \
                             capability statement requires: {}",
                            unexercised
                                .iter()
                                .map(|kind| kind.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                }
            }
            (true, frames)
        }
    };

    ShellVerdict {
        name: entry.name.to_owned(),
        recorded,
        frames,
        failures,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod shell_contract_proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn whitespace_only_transcripts_always_pass_with_zero_violations(
            blank_lines in proptest::collection::vec("[ \t]{0,8}", 0..12),
        ) {
            let contract = ShellContract::embedded().unwrap();
            let text = blank_lines.join("\n");
            let violations = check_transcript(contract, &text).unwrap();
            prop_assert!(violations.is_empty());
        }

        #[test]
        fn malformed_transcript_lines_report_exact_one_based_line_number(
            leading_blanks in 0usize..8,
            garbage in "[a-zA-Z0-9_]{1,24}",
        ) {
            let contract = ShellContract::embedded().unwrap();
            let mut text = "\n".repeat(leading_blanks);
            text.push_str(&garbage);
            let err = check_transcript(contract, &text).unwrap_err();
            let expected = format!("transcript line {}", leading_blanks + 1);
            prop_assert!(
                err.to_string().contains(&expected),
                "expected error containing {expected:?}, got {err}"
            );
        }

        #[test]
        fn unknown_client_and_server_frame_types_record_monotonic_violation_indices(
            unknown_types in proptest::collection::vec("nonexistent_[a-z]{1,12}", 1..12),
            is_client in proptest::collection::vec(any::<bool>(), 1..12),
        ) {
            let contract = ShellContract::embedded().unwrap();
            let mut check = Conformance::new(contract);
            let count = unknown_types.len().min(is_client.len());
            for i in 0..count {
                let frame = serde_json::json!({ "type": unknown_types[i] });
                if is_client[i] {
                    check.client(&frame);
                } else {
                    check.server(&frame);
                }
            }
            let violations = check.finish();
            prop_assert!(!violations.is_empty());
            for pair in violations.windows(2) {
                prop_assert!(pair[0].index <= pair[1].index);
            }
        }
    }
}
