//! IRC protocol lines (RFC 1459 / RFC 2812 framing, `IRCv3` message tags):
//! the parse the bridge needs to read what arrives, and the name rules
//! for channels and nicks with RFC 1459 case folding.
//!
//! The parser is deliberately small. It reads one line, with or without
//! its trailing CR LF, into optional tags, an optional source prefix, a
//! command and its parameters. It never interprets a command; the bridge
//! decides what a line means.

use std::collections::BTreeMap;
use std::fmt;

/// Longest line accepted, tags included: 8191 bytes of tags plus the
/// 512-byte message body that `IRCv3` allows.
pub const MAX_LINE_BYTES: usize = 8191 + 512;

/// Longest channel name accepted, in bytes (RFC 2812 allows 50).
pub const MAX_CHANNEL_LEN: usize = 50;

/// Longest nick accepted, in bytes.
pub const MAX_NICK_LEN: usize = 32;

/// One parsed IRC line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    /// `IRCv3` message tags, unescaped. A tag without a value maps to "".
    pub tags: BTreeMap<String, String>,
    /// The source prefix without its leading `:`, when present.
    pub prefix: Option<String>,
    /// The command, upper-cased (`PRIVMSG`, `NOTICE`, a numeric, ...).
    pub command: String,
    /// The parameters in order; the trailing parameter is the last one.
    pub params: Vec<String>,
}

impl Line {
    /// The nick of the prefix: the part before `!` or `@`, when the
    /// prefix names a user.
    #[must_use]
    pub fn source_nick(&self) -> Option<&str> {
        let prefix = self.prefix.as_deref()?;
        let end = prefix.find(['!', '@']).unwrap_or(prefix.len());
        let nick = &prefix[..end];
        (!nick.is_empty()).then_some(nick)
    }
}

/// Why a line did not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    /// The line is empty after its line ending is removed.
    Empty,
    /// The line is longer than [`MAX_LINE_BYTES`].
    TooLong(usize),
    /// The line carries a NUL, or a CR or LF before its end.
    ControlCharacter,
    /// The line has tags or a prefix but no command.
    NoCommand,
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("IRC line is empty"),
            Self::TooLong(len) => {
                write!(
                    f,
                    "IRC line is {len} bytes, over the {MAX_LINE_BYTES}-byte limit"
                )
            }
            Self::ControlCharacter => f.write_str("IRC line carries NUL, CR or LF"),
            Self::NoCommand => f.write_str("IRC line has no command"),
        }
    }
}

impl std::error::Error for LineError {}

/// Parse one IRC line.
///
/// # Errors
///
/// [`LineError`] when the line is empty, too long, carries a control
/// character inside it, or has no command.
pub fn parse(raw: &str) -> Result<Line, LineError> {
    let raw = raw
        .strip_suffix("\r\n")
        .or_else(|| raw.strip_suffix('\n'))
        .unwrap_or(raw);
    if raw.len() > MAX_LINE_BYTES {
        return Err(LineError::TooLong(raw.len()));
    }
    if raw.contains(['\0', '\r', '\n']) {
        return Err(LineError::ControlCharacter);
    }
    if raw.trim().is_empty() {
        return Err(LineError::Empty);
    }
    let mut rest = raw;
    let mut line = Line::default();
    if let Some(after) = rest.strip_prefix('@') {
        let (tags, tail) = split_token(after);
        line.tags = parse_tags(tags);
        rest = tail;
    }
    if let Some(after) = rest.strip_prefix(':') {
        let (prefix, tail) = split_token(after);
        if !prefix.is_empty() {
            line.prefix = Some(prefix.to_owned());
        }
        rest = tail;
    }
    let (command, mut rest) = split_token(rest);
    if command.is_empty() {
        return Err(LineError::NoCommand);
    }
    line.command = command.to_ascii_uppercase();
    while !rest.is_empty() {
        if let Some(trailing) = rest.strip_prefix(':') {
            line.params.push(trailing.to_owned());
            break;
        }
        let (param, tail) = split_token(rest);
        line.params.push(param.to_owned());
        rest = tail;
    }
    Ok(line)
}

/// The token before the first space, and the rest after any run of
/// spaces.
fn split_token(input: &str) -> (&str, &str) {
    input.find(' ').map_or((input, ""), |at| {
        (&input[..at], input[at..].trim_start_matches(' '))
    })
}

fn parse_tags(raw: &str) -> BTreeMap<String, String> {
    let mut tags = BTreeMap::new();
    for item in raw.split(';').filter(|item| !item.is_empty()) {
        let (key, value) = item.split_once('=').unwrap_or((item, ""));
        if key.is_empty() {
            continue;
        }
        tags.insert(key.to_owned(), unescape_tag_value(value));
    }
    tags
}

/// Unescape an `IRCv3` tag value: `\:` is `;`, `\s` a space, `\\` a
/// backslash, `\r` and `\n` themselves; any other escaped character
/// stands for itself and a lone trailing backslash is dropped.
fn unescape_tag_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some(':') => out.push(';'),
            Some('s') => out.push(' '),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// RFC 1459 case folding: ASCII letters lower-cased, and `[`, `]`, `\`,
/// `~` folded to `{`, `}`, `|`, `^`.
#[must_use]
pub fn fold(name: &str) -> String {
    name.chars()
        .map(|ch| match ch {
            '[' => '{',
            ']' => '}',
            '\\' => '|',
            '~' => '^',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

/// A channel name, kept in its RFC 1459 folded form so two spellings of
/// one channel compare equal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Channel(String);

/// A nick, kept in its RFC 1459 folded form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Nick(String);

/// Why a channel or nick name was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    /// The channel does not start with `#` or `&`, or is too short or
    /// too long, or holds a space, comma, BEL or control character.
    Channel(String),
    /// The nick is empty, too long, starts with a digit or `-`, or holds
    /// a character outside the RFC 2812 nick set.
    Nick(String),
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Channel(name) => write!(f, "not an IRC channel name: {name:?}"),
            Self::Nick(name) => write!(f, "not an IRC nick: {name:?}"),
        }
    }
}

impl std::error::Error for NameError {}

impl Channel {
    /// A channel name: `#` or `&`, then 1 to 49 bytes with no space,
    /// comma, BEL or other control character.
    ///
    /// # Errors
    ///
    /// [`NameError::Channel`] when the name breaks those rules.
    pub fn new(name: &str) -> Result<Self, NameError> {
        let ok = (2..=MAX_CHANNEL_LEN).contains(&name.len())
            && name.starts_with(['#', '&'])
            && !name
                .chars()
                .any(|ch| ch == ' ' || ch == ',' || ch.is_control());
        if ok {
            Ok(Self(fold(name)))
        } else {
            Err(NameError::Channel(name.to_owned()))
        }
    }

    /// The folded name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Nick {
    /// A nick: 1 to [`MAX_NICK_LEN`] bytes of ASCII letters, digits and
    /// the specials `[`, `]`, `\`, a backtick, `_`, `^`, `{`, `|`, `}` and
    /// `-`, not starting with a digit or `-`.
    ///
    /// # Errors
    ///
    /// [`NameError::Nick`] when the name breaks those rules.
    pub fn new(name: &str) -> Result<Self, NameError> {
        let allowed = |ch: char| ch.is_ascii_alphanumeric() || "[]\\`_^{|}-".contains(ch);
        let ok = (1..=MAX_NICK_LEN).contains(&name.len())
            && name.chars().all(allowed)
            && !name.starts_with(|ch: char| ch.is_ascii_digit() || ch == '-');
        if ok {
            Ok(Self(fold(name)))
        } else {
            Err(NameError::Nick(name.to_owned()))
        }
    }

    /// The folded nick.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Nick {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
