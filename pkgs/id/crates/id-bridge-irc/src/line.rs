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

    /// The `(user, host)` pair from a `nick!user@host` or `user@host` prefix.
    ///
    /// Returns `None` when the prefix is absent, has no `@`, or has an empty host.
    #[must_use]
    pub fn source_user_host(&self) -> Option<(&str, &str)> {
        let prefix = self.prefix.as_deref()?;
        let after_nick = prefix.split_once('!').map_or(prefix, |(_, rest)| rest);
        let (user, host) = after_nick.split_once('@')?;
        (!user.is_empty() && !host.is_empty()).then_some((user, host))
    }

    /// The final parameter on the line (the IRC trailing payload), if any.
    #[must_use]
    pub fn trailing(&self) -> Option<&str> {
        self.params.last().map(String::as_str)
    }

    /// Look up one `IRCv3` message tag value by key.
    #[must_use]
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags.get(key).map(String::as_str)
    }

    /// Return `true` when `command` is a 3-digit ASCII IRC numeric reply (e.g. `"001"`).
    #[must_use]
    pub fn is_numeric(&self) -> bool {
        self.command.len() == 3 && self.command.bytes().all(|b| b.is_ascii_digit())
    }

    /// Format this [`Line`] back into an RFC 1459 / `IRCv3` wire line ending in `\r\n`.
    ///
    /// # Errors
    ///
    /// Returns [`LineError::NoCommand`] when `command` is empty,
    /// [`LineError::ControlCharacter`] when any field contains NUL, CR, or LF
    /// (outside escaped tag values), or [`LineError::TooLong`] when the wire
    /// payload before `\r\n` exceeds [`MAX_LINE_BYTES`].
    pub fn to_wire_line(&self) -> Result<String, LineError> {
        if self.command.is_empty() {
            return Err(LineError::NoCommand);
        }
        let has_ctl = |s: &str| s.contains(['\0', '\r', '\n']);
        if has_ctl(&self.command)
            || self.prefix.as_deref().is_some_and(has_ctl)
            || self.params.iter().any(|p| has_ctl(p))
            || self.tags.keys().any(|k| has_ctl(k))
            || self.tags.values().any(|v| v.contains('\0'))
        {
            return Err(LineError::ControlCharacter);
        }

        let mut out = String::new();
        if !self.tags.is_empty() {
            out.push('@');
            for (idx, (k, v)) in self.tags.iter().enumerate() {
                if idx > 0 {
                    out.push(';');
                }
                out.push_str(k);
                if !v.is_empty() {
                    out.push('=');
                    out.push_str(&escape_tag_value(v));
                }
            }
            out.push(' ');
        }
        if let Some(prefix) = &self.prefix
            && !prefix.is_empty()
        {
            out.push(':');
            out.push_str(prefix);
            out.push(' ');
        }
        out.push_str(&self.command.to_ascii_uppercase());
        let last_idx = self.params.len().saturating_sub(1);
        for (idx, param) in self.params.iter().enumerate() {
            out.push(' ');
            let needs_colon = idx == last_idx
                && (param.is_empty() || param.contains(' ') || param.starts_with(':'));
            if needs_colon {
                out.push(':');
            }
            out.push_str(param);
        }
        if out.len() > MAX_LINE_BYTES {
            return Err(LineError::TooLong(out.len()));
        }
        out.push_str("\r\n");
        Ok(out)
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

/// Escape an `IRCv3` tag value: `;` becomes `\:`, space becomes `\s`,
/// `\` becomes `\\`, CR becomes `\r`, and LF becomes `\n`.
#[must_use]
pub fn escape_tag_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            ';' => out.push_str("\\:"),
            ' ' => out.push_str("\\s"),
            '\\' => out.push_str("\\\\"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out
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

    /// Return `true` when this is a server-local channel (`&...`).
    #[must_use]
    pub fn is_local(&self) -> bool {
        self.0.starts_with('&')
    }

    /// Return `true` when this is a network-wide channel (`#...`).
    #[must_use]
    pub fn is_network(&self) -> bool {
        self.0.starts_with('#')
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn wire_line_and_ircv3_tag_escaping_roundtrip() {
        let mut tags = BTreeMap::new();
        tags.insert("id".to_owned(), "msg;1 two\\three\nfour".to_owned());
        tags.insert("flag".to_owned(), String::new());
        let line = Line {
            tags,
            prefix: Some("alice!user@host.example".to_owned()),
            command: "privmsg".to_owned(),
            params: vec!["#general".to_owned(), "hello: world!".to_owned()],
        };

        assert_eq!(line.source_nick(), Some("alice"));
        assert_eq!(line.source_user_host(), Some(("user", "host.example")));
        assert_eq!(line.trailing(), Some("hello: world!"));
        assert_eq!(line.tag("id"), Some("msg;1 two\\three\nfour"));
        assert_eq!(line.tag("missing"), None);
        assert!(!line.is_numeric());

        let wire = line.to_wire_line().unwrap();
        assert!(wire.ends_with("\r\n"));
        let reparsed = parse(&wire).unwrap();
        assert_eq!(reparsed.command, "PRIVMSG");
        assert_eq!(reparsed.prefix, line.prefix);
        assert_eq!(reparsed.params, line.params);
        assert_eq!(reparsed.tags, line.tags);
    }

    #[test]
    fn numeric_detection_wire_errors_and_channel_scope_helpers() {
        let numeric = parse(":irc.example 001 alice :Welcome").unwrap();
        assert!(numeric.is_numeric());
        assert_eq!(numeric.source_user_host(), None);

        let empty_cmd = Line::default();
        assert_eq!(empty_cmd.to_wire_line(), Err(LineError::NoCommand));

        let ctl = Line {
            command: "PRIVMSG".to_owned(),
            params: vec!["#room".to_owned(), "bad\nline".to_owned()],
            ..Line::default()
        };
        assert_eq!(ctl.to_wire_line(), Err(LineError::ControlCharacter));

        let net = Channel::new("#Rust").unwrap();
        assert!(net.is_network());
        assert!(!net.is_local());

        let local = Channel::new("&Ops").unwrap();
        assert!(local.is_local());
        assert!(!local.is_network());
    }
}
