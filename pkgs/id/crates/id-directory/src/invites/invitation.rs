//! What a joiner pastes: a bare ticket, or an `id:join?` link that names the inviter.

use anyhow::{Context, Result, anyhow, ensure};
use iroh_tickets::endpoint::EndpointTicket;

const SCHEME: &str = "id:join?";

/// The most characters a paste form may occupy (§1).
///
/// The budget keeps a paste form intact in any chat. Minting refuses a longer
/// form; a ticket that would exceed the budget is not minted — the minter
/// drops direct addresses (the relay path still works) rather than emitting
/// a link chat clients will mangle.
pub const MAX_PASTE_CHARS: usize = 512;

/// A pasted ticket, or a link that names the inviter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invitation {
    /// A bare ticket. It names no inviter, so no event can be checked against a key.
    Ticket(EndpointTicket),
    /// A link: the group, the inviter's account key, and the ticket.
    Link {
        /// The group's ID.
        group: [u8; 32],
        /// The inviter's account key, the trust anchor for the invite event.
        by: [u8; 32],
        /// The endpoint to dial.
        ticket: EndpointTicket,
    },
}

impl Invitation {
    /// Mints a bare-ticket invitation, refusing a paste form over the
    /// [`MAX_PASTE_CHARS`] budget.
    ///
    /// # Errors
    ///
    /// Fails if the ticket's paste form exceeds the budget.
    pub fn bare(ticket: EndpointTicket) -> Result<Self> {
        let invitation = Self::Ticket(ticket);
        invitation.check_paste_budget()?;
        Ok(invitation)
    }

    /// Mints a link invitation naming the inviter, refusing a paste form over
    /// the [`MAX_PASTE_CHARS`] budget.
    ///
    /// # Errors
    ///
    /// Fails if the link's paste form exceeds the budget.
    pub fn link(group: [u8; 32], by: [u8; 32], ticket: EndpointTicket) -> Result<Self> {
        ensure!(group != [0u8; 32], "the group ID cannot be all zeros");
        ensure!(by != [0u8; 32], "the inviter key cannot be all zeros");
        let invitation = Self::Link { group, by, ticket };
        invitation.check_paste_budget()?;
        Ok(invitation)
    }

    /// The §1 paste budget, checked at mint: the rendered form must fit.
    fn check_paste_budget(&self) -> Result<()> {
        let chars = self.to_string().chars().count();
        ensure!(
            chars <= MAX_PASTE_CHARS,
            "an invitation's paste form is {chars} characters, over the {MAX_PASTE_CHARS}-character budget"
        );
        Ok(())
    }

    /// Reads a pasted ticket or an `id:join?` link. Surrounding whitespace is ignored.
    ///
    /// # Errors
    ///
    /// Fails if the text is neither a standard endpoint ticket nor a well-formed link.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let chars = text.chars().count();
        ensure!(
            chars <= MAX_PASTE_CHARS,
            "an invitation's paste form is {chars} characters, over the {MAX_PASTE_CHARS}-character budget"
        );
        if let Some(query) = text.strip_prefix(SCHEME) {
            return parse_link(query);
        }
        let ticket = parse_ticket(text)
            .context("not an invitation: expected an endpoint ticket or an id:join link")?;
        Ok(Self::Ticket(ticket))
    }

    /// The ticket to dial.
    #[must_use]
    pub const fn ticket(&self) -> &EndpointTicket {
        match self {
            Self::Ticket(ticket) | Self::Link { ticket, .. } => ticket,
        }
    }

    /// The inviter's account key, if the invitation names one.
    #[must_use]
    pub const fn inviter(&self) -> Option<[u8; 32]> {
        match self {
            Self::Ticket(_) => None,
            Self::Link { by, .. } => Some(*by),
        }
    }
}

/// The paste form: a ticket as it is, or an `id:join?` link. A link's ticket needs no escaping,
/// since a ticket is a fixed prefix and lower-case base32.
impl std::fmt::Display for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ticket(ticket) => write!(f, "{ticket}"),
            Self::Link { group, by, ticket } => write!(
                f,
                "{SCHEME}group={}&ticket={ticket}&by={}",
                hex(group),
                hex(by)
            ),
        }
    }
}

/// Lower-case hex, two characters per byte.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn parse_ticket(text: &str) -> Result<EndpointTicket> {
    text.parse::<EndpointTicket>()
        .map_err(|error| anyhow!("{error}"))
}

fn parse_link(query: &str) -> Result<Invitation> {
    let mut group = None;
    let mut by = None;
    let mut ticket = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (field, value) = pair.split_once('=').context("a link field needs =")?;
        match field {
            "group" => {
                ensure!(group.is_none(), "duplicate group field in link");
                group = Some(value);
            }
            "by" => {
                ensure!(by.is_none(), "duplicate by field in link");
                by = Some(value);
            }
            "ticket" => {
                ensure!(ticket.is_none(), "duplicate ticket field in link");
                ticket = Some(value);
            }
            _ => {}
        }
    }
    let group = parse_hex32(group.context("a link needs group=")?, "the group ID")?;
    let by = parse_hex32(
        by.context("a link needs by=, the inviter's key")?,
        "the inviter key",
    )?;
    ensure!(group != [0u8; 32], "the group ID cannot be all zeros");
    ensure!(by != [0u8; 32], "the inviter key cannot be all zeros");
    let ticket = parse_ticket(ticket.context("a link needs ticket=")?)
        .context("the link's ticket is not an endpoint ticket")?;
    Ok(Invitation::Link { group, by, ticket })
}

/// Reads 64 hex characters as 32 bytes. Upper and lower case are both accepted.
fn parse_hex32(text: &str, what: &str) -> Result<[u8; 32]> {
    let bytes = text.as_bytes();
    ensure!(
        bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit),
        "{what} must be 64 hex characters"
    );
    let mut out = [0u8; 32];
    for (slot, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0.iter()) {
        *slot = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use iroh_base::{EndpointAddr, SecretKey, TransportAddr};

    fn make_ticket(seed: u8) -> EndpointTicket {
        let id = SecretKey::from_bytes(&[seed; 32]).public();
        let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
        EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
    }

    #[test]
    fn parse_refuses_oversized_padded_link() {
        let ticket = make_ticket(7);
        let link = Invitation::link([0x11u8; 32], [0x22u8; 32], ticket).unwrap();
        let padded = format!("{link}&pad={}", "x".repeat(MAX_PASTE_CHARS));
        assert!(padded.chars().count() > MAX_PASTE_CHARS);
        let err = Invitation::parse(&padded).unwrap_err();
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[test]
    fn link_and_parse_refuse_all_zero_group_or_inviter() {
        let ticket = make_ticket(9);
        assert!(Invitation::link([0u8; 32], [0x22u8; 32], ticket.clone()).is_err());
        assert!(Invitation::link([0x11u8; 32], [0u8; 32], ticket.clone()).is_err());

        let zero_hex = "00".repeat(32);
        let nonzero_hex = "22".repeat(32);
        let bad_group = format!("{SCHEME}group={zero_hex}&ticket={ticket}&by={nonzero_hex}");
        assert!(Invitation::parse(&bad_group).is_err());

        let bad_by = format!("{SCHEME}group={nonzero_hex}&ticket={ticket}&by={zero_hex}");
        assert!(Invitation::parse(&bad_by).is_err());
    }

    #[test]
    fn parse_refuses_duplicate_link_fields() {
        let ticket = make_ticket(13);
        let g1 = "11".repeat(32);
        let g2 = "22".repeat(32);
        let by = "33".repeat(32);
        let dup_group = format!("{SCHEME}group={g1}&group={g2}&ticket={ticket}&by={by}");
        assert!(Invitation::parse(&dup_group).is_err());

        let dup_by = format!("{SCHEME}group={g1}&ticket={ticket}&by={by}&by={g2}");
        assert!(Invitation::parse(&dup_by).is_err());

        let dup_ticket = format!("{SCHEME}group={g1}&ticket={ticket}&ticket={ticket}&by={by}");
        assert!(Invitation::parse(&dup_ticket).is_err());
    }
}
