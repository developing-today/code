//! Fluent Bit config lint: filesystem buffering bounds
//! (code#25251).
//!
//! Fluent Bit inputs buffer records in chunks. With the default
//! memory buffering, a slow or dead output back-pressures into a
//! fixed memory ceiling and records are dropped when it fills;
//! `storage.type filesystem` moves the buffer to disk, where the
//! equivalent failure is an unbounded disk fill unless the two
//! bounds are set:
//!
//! * `storage.max_chunks_up` — how many chunks of this input may
//!   be "up" (in memory / being processed) at once;
//! * `storage.total_limit_size` — the total on-disk budget for
//!   the input's chunks (e.g. `100M`, `1G`).
//!
//! And one setting becomes a lie under filesystem buffering:
//! `Mem_Buf_Limit` caps the *memory* buffer. On a
//! filesystem-backed input it has no effect (the chunk filesystem
//! layer owns the accounting), so a config that sets it is
//! claiming a bound that does not exist.
//!
//! The lint contract (the issue's three checks):
//!
//! 1. Every input the caller names *critical* must set
//!    `storage.type filesystem`.
//! 2. A critical filesystem-backed input must set both bounds,
//!    each to a positive, finite value.
//! 3. `Mem_Buf_Limit` on any filesystem-backed input is flagged.
//!
//! The module is deliberately transport-free: it parses the
//! classic Fluent Bit configuration format (sections such as
//! `[INPUT]` with `Key Value` pairs, `#` comments) as text, so
//! the contract can be tested in the crate's normal test path.

/// One way an input fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A critical input does not set `storage.type filesystem`
    /// (absent means the memory default; any other value names
    /// it). Carries the effective value.
    StorageNotFilesystem(String),
    /// A critical filesystem-backed input sets no
    /// `storage.max_chunks_up`.
    MissingMaxChunksUp,
    /// `storage.max_chunks_up` is present but not a positive
    /// integer; carries the raw value.
    MaxChunksUpNotPositiveInt(String),
    /// A critical filesystem-backed input sets no
    /// `storage.total_limit_size`.
    MissingTotalLimitSize,
    /// `storage.total_limit_size` is present but not a positive
    /// size (a number with an optional `K`/`M`/`G` suffix);
    /// carries the raw value.
    TotalLimitSizeNotPositiveSize(String),
    /// `Mem_Buf_Limit` is set on a filesystem-backed input,
    /// where it has no effect.
    MemBufLimitOnFilesystem,
}

/// One input's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The input's `Name` property (the plugin name, e.g.
    /// `tail`), or `""` when the section names none.
    pub plugin: String,
    /// The input's `Tag` property when set, else the section's
    /// 1-based position among `[INPUT]` sections as `input #N`.
    pub input: String,
    /// Every problem found, in check order.
    pub problems: Vec<Problem>,
}

/// One parsed `[INPUT]` section: `(key, value)` pairs with keys
/// lower-cased (Fluent Bit property names are case-insensitive).
struct InputSection {
    props: Vec<(String, String)>,
    index: usize,
}

impl InputSection {
    fn get(&self, key: &str) -> Option<&str> {
        self.props
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn storage_is_filesystem(&self) -> bool {
        self.get("storage.type")
            .is_some_and(|v| v.eq_ignore_ascii_case("filesystem"))
    }
}

/// Parse the classic config format's `[INPUT]` sections.
fn input_sections(config: &str) -> Vec<InputSection> {
    let mut sections: Vec<InputSection> = Vec::new();
    let mut current: Option<InputSection> = None;
    let mut in_input = false;
    for raw in config.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            in_input = line[1..line.len() - 1].trim().eq_ignore_ascii_case("input");
            if in_input {
                current = Some(InputSection {
                    props: Vec::new(),
                    index: sections.len() + 1,
                });
            }
            continue;
        }
        if in_input {
            if let Some(section) = current.as_mut() {
                // `Key Value` — the value may itself contain
                // spaces; split on the first whitespace run.
                let mut parts = line.splitn(2, |c: char| c.is_whitespace());
                let key = parts.next().unwrap_or("").to_lowercase();
                let value = parts.next().unwrap_or("").trim().to_string();
                if !key.is_empty() {
                    section.props.push((key, value));
                }
            }
        }
    }
    if let Some(section) = current.take() {
        sections.push(section);
    }
    sections
}

/// Parse a Fluent Bit size (`storage.total_limit_size`): a
/// positive integer byte count with an optional binary suffix
/// (`K`, `M`, `G`, case-insensitive, optional trailing `B`).
/// Returns the byte count.
fn parse_size(raw: &str) -> Option<u64> {
    let s = raw.trim();
    let s = s.strip_suffix(['B', 'b']).unwrap_or(s);
    let (digits, mult) = match s.chars().last() {
        Some('K' | 'k') => (&s[..s.len() - 1], 1u64 << 10),
        Some('M' | 'm') => (&s[..s.len() - 1], 1u64 << 20),
        Some('G' | 'g') => (&s[..s.len() - 1], 1u64 << 30),
        _ => (s, 1u64),
    };
    let n: u64 = digits.trim().parse().ok()?;
    if n == 0 {
        return None;
    }
    n.checked_mul(mult)
}

/// Lint a Fluent Bit classic config. `critical` names the input
/// plugins (their `Name` property, matched case-insensitively)
/// that must be filesystem-backed with both bounds set; the
/// `Mem_Buf_Limit` check applies to every input.
pub fn lint(config: &str, critical: &[&str]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for section in input_sections(config) {
        let plugin = section.get("name").unwrap_or("").to_string();
        let input = section
            .get("tag")
            .map(str::to_string)
            .unwrap_or_else(|| format!("input #{}", section.index));
        let is_critical = critical.iter().any(|c| c.eq_ignore_ascii_case(&plugin));
        let filesystem = section.storage_is_filesystem();
        let mut problems = Vec::new();
        if is_critical && !filesystem {
            let effective = section.get("storage.type").unwrap_or("memory").to_string();
            problems.push(Problem::StorageNotFilesystem(effective));
        }
        if is_critical && filesystem {
            match section.get("storage.max_chunks_up") {
                None => problems.push(Problem::MissingMaxChunksUp),
                Some(v) => match v.parse::<u64>() {
                    Ok(n) if n > 0 => {}
                    _ => problems.push(Problem::MaxChunksUpNotPositiveInt(v.to_string())),
                },
            }
            match section.get("storage.total_limit_size") {
                None => problems.push(Problem::MissingTotalLimitSize),
                Some(v) => {
                    if parse_size(v).is_none() {
                        problems.push(Problem::TotalLimitSizeNotPositiveSize(v.to_string()));
                    }
                }
            }
        }
        if filesystem && section.get("mem_buf_limit").is_some() {
            problems.push(Problem::MemBufLimitOnFilesystem);
        }
        if !problems.is_empty() {
            findings.push(Finding {
                plugin,
                input,
                problems,
            });
        }
    }
    findings
}
