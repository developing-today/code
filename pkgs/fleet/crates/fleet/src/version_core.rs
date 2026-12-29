//! Fleet version core — derivation v2 (issue #25900).
//!
//! The library that computes versions from git tags per the landed
//! version-algebra spec,
//! `doc/2026-12-15T12-07-22Z_design_version-algebra/spec.md` (the
//! deliverable of #25899, series item 4 of epic #25896; design of
//! record `doc/2026-12-15T08-58-05Z_design_unified-deploy-pmid/
//! design.md` §6). This module is the spec's §5 "version core": a
//! pure function of (a) the current tag set of the affected lines,
//! (b) the ledger, and (c) the deploy's declared inputs. It does no
//! I/O: callers (the deploy engine of #25902/#25903, `fleet build`
//! of #25901) read tags and the ledger, hand the record in, and
//! publish the returned plan. The older derivation grammar of #8566
//! lives in `derived_version.rs` and is unchanged; §7.4 of the spec
//! carries it forward as the *derived* (never minted) form, and
//! [`derived_version`] here reproduces that shape.
//!
//! Every property test in `version_core::tests` names its oracle
//! from spec §14; the oracle name in a test's doc comment is the
//! naming contract between the spec and this implementation.
//!
//! Canonical serializations defined here (the spec fixes the
//! fields, this module fixes their text form):
//!   * the `release-attestation:v1` annotation block (§9 / R-ATT-1);
//!   * the §7.3 build-metadata section (field order is normative).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The repository itself is a unit named `repo` (spec §2).
pub const REPO_UNIT: &str = "repo";

/// A refusal: the fail-closed outcomes of spec §11. A refusal mints
/// nothing. `MajorNotZero` (§11 item 4) has no variant because it is
/// unconstructible: [`CleanVersion`] has no major field and its
/// parser rejects any major but `0` (R-DOM-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// §11.1 — a clean-minting operation whose commit is not on `main`.
    NotOnMain,
    /// §11.2 — the gate is not green for the exact commit.
    GateNotGreen,
    /// §11.3 / R-BUMP-5 — a requested or planned version is not
    /// exactly-next over the record at decision time.
    NotExactlyNext {
        unit: String,
        expected: String,
        requested: String,
    },
    /// §11.3 / R-TAG-3 — the tag name exists at a different commit.
    TagTakenByDifferentCommit { name: String },
    /// §11.5 / R-KIND-1 — the invoked kind contradicts the kind
    /// derived from (ref, target set).
    KindMismatch {
        invoked: &'static str,
        derived: &'static str,
    },
    /// §11.6 — the release source tag is missing or unattested (an
    /// unreadable attestation is a nonexistent attestation).
    UnattestedSource { name: String },
    /// A named tag does not exist in the record at all.
    NoSuchTag { name: String },
    /// The named tag exists but is not a prerelease.
    NotAPrerelease { name: String },
    /// §11.6 — the artifact self-reports a version different from
    /// the clean version being released.
    SelfReportMismatch { expected: String, reported: String },
    /// §11.7 / R-PRE-5 — the artifact's version carries `.dirty`.
    DirtyArtifact,
    /// §11.9 — an input slugifies to empty.
    EmptySlug,
    /// §11.10 — a unit in the deploy is not in the registry.
    UnknownUnit(String),
    /// The same unit appears twice in one deploy.
    DuplicateUnit(String),
    /// A caller input violates a lexical rule (SHA shape, datetime
    /// shape, unit-name grammar). The payload names the rule.
    InvalidInput(&'static str),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotOnMain => write!(f, "refused: deploy commit is not on main"),
            Refusal::GateNotGreen => {
                write!(f, "refused: gate is not green for the deploy commit")
            }
            Refusal::NotExactlyNext {
                unit,
                expected,
                requested,
            } => write!(
                f,
                "refused: version {requested} for unit {unit} is not exactly-next (expected {expected})"
            ),
            Refusal::TagTakenByDifferentCommit { name } => {
                write!(
                    f,
                    "refused: tag {name} already exists at a different commit"
                )
            }
            Refusal::KindMismatch { invoked, derived } => write!(
                f,
                "refused: invoked kind {invoked} contradicts derived kind {derived}"
            ),
            Refusal::UnattestedSource { name } => {
                write!(f, "refused: source tag {name} is missing or unattested")
            }
            Refusal::NoSuchTag { name } => write!(f, "refused: no such tag in the record: {name}"),
            Refusal::NotAPrerelease { name } => {
                write!(f, "refused: tag {name} is not a prerelease")
            }
            Refusal::SelfReportMismatch { expected, reported } => write!(
                f,
                "refused: artifact self-reports {reported}, expected {expected}"
            ),
            Refusal::DirtyArtifact => write!(f, "refused: artifact version carries .dirty"),
            Refusal::EmptySlug => write!(f, "refused: input slugifies to empty"),
            Refusal::UnknownUnit(u) => write!(f, "refused: unit {u} is not in the registry"),
            Refusal::DuplicateUnit(u) => {
                write!(f, "refused: unit {u} appears twice in one deploy")
            }
            Refusal::InvalidInput(why) => write!(f, "refused: invalid input: {why}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// A clean version `0.<minor>.<patch>` (spec §2). The major segment
/// is pinned at 0 by construction (R-DOM-1): there is no major
/// field, and the parser accepts no other major.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CleanVersion {
    pub minor: u64,
    pub patch: u64,
}

impl CleanVersion {
    /// The first version of every line (§5.1, §11.3).
    pub const INITIAL: CleanVersion = CleanVersion { minor: 1, patch: 0 };

    /// Parse the bare form `0.Y.Z` — the spelling version files
    /// carry (R-DOM-2) and the core of every tag. Segments are
    /// `nat` (§4): no leading zeros. Any major but `0` is rejected.
    pub fn parse_bare(text: &str) -> Option<CleanVersion> {
        let mut parts = text.split('.');
        if parts.next()? != "0" {
            return None;
        }
        let minor = parse_nat(parts.next()?)?;
        let patch = parse_nat(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(CleanVersion { minor, patch })
    }

    /// `bumpMinor(0.Y.Z) = 0.(Y+1).0` (§5.1).
    pub fn bump_minor(self) -> CleanVersion {
        CleanVersion {
            minor: self.minor + 1,
            patch: 0,
        }
    }

    /// `bumpPatch(0.Y.Z) = 0.Y.(Z+1)` (§5.1).
    pub fn bump_patch(self) -> CleanVersion {
        CleanVersion {
            minor: self.minor,
            patch: self.patch + 1,
        }
    }
}

impl fmt::Display for CleanVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0.{}.{}", self.minor, self.patch)
    }
}

/// `nat` (§4): `0`, or a non-zero digit followed by digits — no
/// leading zeros.
fn parse_nat(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

/// The classification of a unit's change since its last clean tag
/// (§2, §5.3). Under the 0.x discipline a breaking change is
/// `Feature` — minor is the largest bump that exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeClass {
    Feature,
    Fix,
}

impl ChangeClass {
    pub fn name(self) -> &'static str {
        match self {
            ChangeClass::Feature => "feature",
            ChangeClass::Fix => "fix",
        }
    }
}

/// `next(u, class)` (§5.1): `0.1.0` when the line has no clean tag,
/// else the class bump of the last clean version.
pub fn next_version(last: Option<CleanVersion>, class: ChangeClass) -> CleanVersion {
    match last {
        None => CleanVersion::INITIAL,
        Some(v) => match class {
            ChangeClass::Feature => v.bump_minor(),
            ChangeClass::Fix => v.bump_patch(),
        },
    }
}

/// R-BUMP-3 change-class determination, in precedence order:
/// (1) an explicit class declared on the deploy invocation;
/// (2) merged change metadata since the last clean tag — `feature`
/// if any merged change is feature, else `fix`;
/// (3) the default, `fix`.
pub fn classify_change(
    explicit: Option<ChangeClass>,
    metadata: Option<&[ChangeClass]>,
) -> ChangeClass {
    if let Some(class) = explicit {
        return class;
    }
    if let Some(changes) = metadata {
        if changes.contains(&ChangeClass::Feature) {
            return ChangeClass::Feature;
        }
        return ChangeClass::Fix;
    }
    ChangeClass::Fix
}

/// Unit-name grammar (§2): lowercase ASCII letters, digits, and
/// hyphens; must not begin or end with a hyphen.
pub fn valid_unit_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// The §7.3.1 slug rule: lowercase; replace every maximal run of
/// characters outside `[a-z0-9-]` with a single `-`; strip
/// leading/trailing `-`; truncate to 39 characters and re-strip a
/// trailing `-`. An input that slugifies to empty refuses (§11.9).
/// (Distinct from `derived_version::slugify_branch`, the #8566
/// derivation slug with its 32-char cap and `feature` fallback —
/// that grammar is carried, not revised, by the spec.)
pub fn slugify(input: &str) -> Result<String, Refusal> {
    let mut out = String::new();
    let mut pending_sep = false;
    for ch in input.chars() {
        let lc = ch.to_ascii_lowercase();
        if lc.is_ascii_lowercase() || lc.is_ascii_digit() || lc == '-' {
            if pending_sep && !out.is_empty() {
                out.push('-');
            }
            pending_sep = false;
            out.push(lc);
        } else {
            pending_sep = true;
        }
    }
    let mut slug = out.trim_matches('-').to_string();
    slug.truncate(39);
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        return Err(Refusal::EmptySlug);
    }
    Ok(slug)
}

/// Is `s` already in slug form (§7.3.1 output shape)?
fn is_slug_form(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// UTC datetime in the §7.3 basic form `YYYYMMDDTHHMMSSZ`.
fn valid_datetime(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 16
        && b[..8].iter().all(|c| c.is_ascii_digit())
        && b[8] == b'T'
        && b[9..15].iter().all(|c| c.is_ascii_digit())
        && b[15] == b'Z'
}

fn is_hex_sha(text: &str, min: usize, max: usize) -> bool {
    text.len() >= min
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The §7.3 build-metadata section: dot-joined fields in exactly
/// this order — branch slug, `g<sha>`, actor slug, `dt<datetime>`,
/// then the Actions-only `run<id>` / `a<attempt>` pair, then the
/// `dirty` marker last. Build metadata is identity, not precedence
/// (R-META-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildMeta {
    pub branch: String,
    pub sha: String,
    pub actor: String,
    pub datetime: String,
    pub run: Option<String>,
    pub attempt: Option<u64>,
    pub dirty: bool,
}

impl BuildMeta {
    /// Build metadata for a mint. Branch and actor are slugified
    /// (§7.3.1); the SHA must be the full 40-hex form minted tags
    /// carry (§13.7); the datetime must be in §7.3 form.
    pub fn new(
        branch_ref: &str,
        sha: &str,
        actor: &str,
        datetime: &str,
        run: Option<(String, u64)>,
    ) -> Result<BuildMeta, Refusal> {
        if !is_hex_sha(sha, 40, 40) {
            return Err(Refusal::InvalidInput(
                "minted build metadata must carry the full 40-hex SHA",
            ));
        }
        if !valid_datetime(datetime) {
            return Err(Refusal::InvalidInput(
                "datetime must be UTC YYYYMMDDTHHMMSSZ",
            ));
        }
        let (run, attempt) = match run {
            Some((id, attempt)) => {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Refusal::InvalidInput("run id must be numeric"));
                }
                (Some(id), Some(attempt))
            }
            None => (None, None),
        };
        Ok(BuildMeta {
            branch: slugify(branch_ref)?,
            sha: sha.to_string(),
            actor: slugify(actor)?,
            datetime: datetime.to_string(),
            run,
            attempt,
            dirty: false,
        })
    }

    /// Parse a §7.3 build-metadata section. Fields out of order,
    /// duplicated, or (except run/attempt/dirty) absent are
    /// rejected (R-META-1). Parsers accept 7–40 hex SHAs (§13.7) so
    /// derived strings still parse where their metadata fits.
    pub fn parse(text: &str) -> Option<BuildMeta> {
        let fields: Vec<&str> = text.split('.').collect();
        if fields.len() < 4 {
            return None;
        }
        if !is_slug_form(fields[0]) {
            return None;
        }
        let sha = fields[1].strip_prefix('g')?;
        if !is_hex_sha(sha, 7, 40) {
            return None;
        }
        if !is_slug_form(fields[2]) {
            return None;
        }
        let datetime = fields[3].strip_prefix("dt")?;
        if !valid_datetime(datetime) {
            return None;
        }
        let mut idx = 4;
        let mut run = None;
        let mut attempt = None;
        if idx < fields.len() {
            if let Some(id) = fields[idx].strip_prefix("run") {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                run = Some(id.to_string());
                idx += 1;
                if idx < fields.len() {
                    if let Some(a) = fields[idx].strip_prefix('a') {
                        if !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit()) {
                            attempt = Some(a.parse().ok()?);
                            idx += 1;
                        }
                    }
                }
            }
        }
        let mut dirty = false;
        if idx < fields.len() && fields[idx] == "dirty" {
            dirty = true;
            idx += 1;
        }
        if idx != fields.len() {
            return None;
        }
        Some(BuildMeta {
            branch: fields[0].to_string(),
            sha: sha.to_string(),
            actor: fields[2].to_string(),
            datetime: datetime.to_string(),
            run,
            attempt,
            dirty,
        })
    }
}

impl fmt::Display for BuildMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.g{}.{}.dt{}",
            self.branch, self.sha, self.actor, self.datetime
        )?;
        if let Some(run) = &self.run {
            write!(f, ".run{run}")?;
            if let Some(attempt) = self.attempt {
                write!(f, ".a{attempt}")?;
            }
        }
        if self.dirty {
            write!(f, ".dirty")?;
        }
        Ok(())
    }
}

/// A full version: a clean core, an optional `dev.<counter>`
/// prerelease (§7), and optional build metadata. Metadata comes in
/// two shapes: the §7.3 minted form ([`BuildMeta`]) and the raw
/// #8566 derived form (`g<sha>[.<slug>]`), kept verbatim in
/// `raw_meta`. At most one of the two is present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub core: CleanVersion,
    pub dev: Option<u64>,
    pub meta: Option<BuildMeta>,
    pub raw_meta: Option<String>,
}

impl Version {
    /// A clean version (no prerelease, no metadata).
    pub fn clean(core: CleanVersion) -> Version {
        Version {
            core,
            dev: None,
            meta: None,
            raw_meta: None,
        }
    }

    pub fn is_clean(&self) -> bool {
        self.dev.is_none() && self.meta.is_none() && self.raw_meta.is_none()
    }

    /// Does this version carry the `.dirty` marker (R-PRE-5)? In
    /// the raw derived form the marker is the last metadata field.
    pub fn is_dirty(&self) -> bool {
        if let Some(meta) = &self.meta {
            return meta.dirty;
        }
        if let Some(raw) = &self.raw_meta {
            return raw.rsplit('.').next() == Some("dirty");
        }
        false
    }

    /// Strict parse for the tag grammar (§4): the metadata
    /// section, if present, must be in §7.3 form. A string that
    /// does not match the grammar in full is not a release version.
    pub fn parse(text: &str) -> Option<Version> {
        let (main, meta_text) = match text.split_once('+') {
            Some((main, meta)) => (main, Some(meta)),
            None => (text, None),
        };
        let meta = match meta_text {
            Some(m) => Some(BuildMeta::parse(m)?),
            None => None,
        };
        let (core_text, dev) = parse_core_and_dev(main)?;
        Some(Version {
            core: core_text,
            dev,
            meta,
            raw_meta: None,
        })
    }

    /// Lenient parse for reporting (e.g. `fleet version` analysing
    /// its own derived version): metadata that is not in §7.3 form
    /// is kept raw instead of rejecting the string.
    pub fn parse_lenient(text: &str) -> Option<Version> {
        let (main, meta_text) = match text.split_once('+') {
            Some((main, meta)) => (main, Some(meta)),
            None => (text, None),
        };
        let (core, dev) = parse_core_and_dev(main)?;
        let (meta, raw_meta) = match meta_text {
            Some(m) => match BuildMeta::parse(m) {
                Some(parsed) => (Some(parsed), None),
                None => (None, Some(m.to_string())),
            },
            None => (None, None),
        };
        Some(Version {
            core,
            dev,
            meta,
            raw_meta,
        })
    }
}

fn parse_core_and_dev(main: &str) -> Option<(CleanVersion, Option<u64>)> {
    match main.split_once('-') {
        Some((core_text, pre)) => {
            let counter = pre.strip_prefix("dev.")?;
            Some((
                CleanVersion::parse_bare(core_text)?,
                Some(parse_nat(counter)?),
            ))
        }
        None => Some((CleanVersion::parse_bare(main)?, None)),
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.core)?;
        if let Some(counter) = self.dev {
            write!(f, "-dev.{counter}")?;
        }
        if let Some(meta) = &self.meta {
            write!(f, "+{meta}")?;
        } else if let Some(raw) = &self.raw_meta {
            write!(f, "+{raw}")?;
        }
        Ok(())
    }
}

/// Which of the §7 shapes a version is: a clean version, a minted
/// prerelease (dev counter + §7.3 metadata), or a derived version
/// (dev counter without §7.3 metadata — the distinction is
/// contextual per R-PRE-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionKind {
    Clean,
    MintedPrerelease,
    DerivedPrerelease,
}

pub fn classify_version(version: &Version) -> VersionKind {
    match version.dev {
        None => VersionKind::Clean,
        Some(_) => {
            if version.meta.is_some() {
                VersionKind::MintedPrerelease
            } else {
                VersionKind::DerivedPrerelease
            }
        }
    }
}

/// R-ORD-1/R-ORD-3 comparison within one line: clean versions by
/// (minor, patch); a prerelease sorts after the clean versions
/// preceding its core and before its own core's clean version;
/// same-core prereleases compare by counter numerically. Build
/// metadata never affects precedence.
pub fn cmp_same_line(a: &Version, b: &Version) -> Ordering {
    a.core.cmp(&b.core).then_with(|| match (a.dev, b.dev) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x.cmp(&y),
    })
}

/// R-PRE-4 derivation (carried from #8566): the derived version of
/// a commit for a unit is `<bumpPatch(lastClean)>-dev.<n>+g<sha>`,
/// with the `0.1.0` core before the first tag. Descriptive only —
/// never minted, never tagged by derivation.
pub fn derived_version(last_clean: Option<CleanVersion>, distance: u64, sha: &str) -> String {
    let core = last_clean
        .map(|v| v.bump_patch())
        .unwrap_or(CleanVersion::INITIAL);
    format!("{core}-dev.{distance}+g{sha}")
}

/// R-PRE-5 local build version: the derived version, with `.dirty`
/// appended to the build metadata iff the tree is dirty.
pub fn local_build_version(
    last_clean: Option<CleanVersion>,
    distance: u64,
    sha: &str,
    dirty: bool,
) -> String {
    let derived = derived_version(last_clean, distance, sha);
    if dirty {
        format!("{derived}.dirty")
    } else {
        derived
    }
}

/// A parsed release tag (§4): the unit and its version. Anything
/// that does not match the grammar in full is not a release tag
/// and parses to `None` (R-DOM-3 — bare-semver and unprefixed
/// decoys are ignored by version computation, never grandfathered).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTag {
    pub unit: String,
    pub version: Version,
}

pub fn parse_tag_name(name: &str) -> Option<ParsedTag> {
    let (unit, rest) = name.split_once('/')?;
    if !valid_unit_name(unit) {
        return None;
    }
    let version_text = rest.strip_prefix('v')?;
    let version = Version::parse(version_text)?;
    Some(ParsedTag {
        unit: unit.to_string(),
        version,
    })
}

/// The one tag form for a version (§3, R-DOM-3): `<unit>/v<version>`.
pub fn tag_name(unit: &str, version: &Version) -> String {
    format!("{unit}/v{version}")
}

/// Cross-line comparison is refused, never guessed (R-ORD-1):
/// returns `None` when the tags are on different lines.
pub fn cmp_tags(a: &ParsedTag, b: &ParsedTag) -> Option<Ordering> {
    if a.unit != b.unit {
        return None;
    }
    Some(cmp_same_line(&a.version, &b.version))
}

/// A one-shot analysis of a version string, for reporting surfaces
/// (`fleet version` / `fleet capabilities` report the core's view
/// of the binary's own derived version).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionAnalysis {
    pub kind: VersionKind,
    pub core: CleanVersion,
    pub counter: Option<u64>,
    pub branch: Option<String>,
    pub sha: Option<String>,
    pub actor: Option<String>,
    pub datetime: Option<String>,
    pub run: Option<String>,
    pub attempt: Option<u64>,
    pub dirty: bool,
}

impl VersionAnalysis {
    /// A one-line human summary of the analysis.
    pub fn summary(&self) -> String {
        let kind = match self.kind {
            VersionKind::Clean => "clean",
            VersionKind::MintedPrerelease => "minted prerelease",
            VersionKind::DerivedPrerelease => "derived prerelease",
        };
        let mut out = format!("{kind} of {}", self.core);
        if let Some(counter) = self.counter {
            out.push_str(&format!(", counter {counter}"));
        }
        if let Some(branch) = &self.branch {
            out.push_str(&format!(", branch {branch}"));
        }
        if let Some(actor) = &self.actor {
            out.push_str(&format!(", actor {actor}"));
        }
        if let Some(dt) = &self.datetime {
            out.push_str(&format!(", at {dt}"));
        }
        if self.dirty {
            out.push_str(", DIRTY");
        }
        out
    }
}

/// Analyse a version string (lenient: derived forms included).
pub fn analyze_version(text: &str) -> Option<VersionAnalysis> {
    let version = Version::parse_lenient(text)?;
    let kind = classify_version(&version);
    let mut analysis = VersionAnalysis {
        kind,
        core: version.core,
        counter: version.dev,
        branch: None,
        sha: None,
        actor: None,
        datetime: None,
        run: None,
        attempt: None,
        dirty: version.is_dirty(),
    };
    if let Some(meta) = &version.meta {
        analysis.branch = Some(meta.branch.clone());
        analysis.sha = Some(meta.sha.clone());
        analysis.actor = Some(meta.actor.clone());
        analysis.datetime = Some(meta.datetime.clone());
        analysis.run = meta.run.clone();
        analysis.attempt = meta.attempt;
    } else if let Some(raw) = &version.raw_meta {
        // #8566 derived form: `g<sha>[.<branch slug>]`.
        for field in raw.split('.') {
            if let Some(sha) = field.strip_prefix('g') {
                if is_hex_sha(sha, 1, 40) {
                    analysis.sha = Some(sha.to_string());
                    continue;
                }
            }
            if field != "dirty" && analysis.branch.is_none() {
                analysis.branch = Some(field.to_string());
            }
        }
    }
    Some(analysis)
}

/// One judged workflow in an attestation (design §4 item 7): name,
/// run id, success, head SHA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRun {
    pub name: String,
    pub run_id: String,
    pub success: bool,
    pub head_sha: String,
}

/// The `release-attestation:v1` block (R-ATT-1): unit, version,
/// commit, gate identity, one run line per judged workflow, actor,
/// tool + its derived version, UTC timestamp. The repo tag of a
/// deploy additionally lists, in `minted_with`, every unit tag
/// minted with it (R-BUMP-6); a repo prerelease's block lists the
/// unit prereleases of its deploy (read by R-PRE-7 promotion).
///
/// Canonical text form (one `key: value` per line, header first):
///
/// ```text
/// release-attestation:v1
/// unit: pm
/// version: 0.6.0
/// commit: <40-hex>
/// gate: main-gate
/// run: fleet-rust-tests 49525802794 success <40-hex>
/// actor: drew
/// tool: fleet 0.4.3-dev.7+g1a2b3c4
/// timestamp: 2026-12-15T12:15:00Z
/// minted-with: pm/v0.6.0
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attestation {
    pub unit: String,
    pub version: String,
    pub commit: String,
    pub gate: String,
    pub runs: Vec<GateRun>,
    pub actor: String,
    pub tool: String,
    pub tool_version: String,
    pub timestamp: String,
    pub minted_with: Vec<String>,
}

impl Attestation {
    /// Render the canonical block (no trailing newline).
    pub fn render(&self) -> String {
        let mut out = String::from("release-attestation:v1");
        out.push_str(&format!("\nunit: {}", self.unit));
        out.push_str(&format!("\nversion: {}", self.version));
        out.push_str(&format!("\ncommit: {}", self.commit));
        out.push_str(&format!("\ngate: {}", self.gate));
        for run in &self.runs {
            out.push_str(&format!(
                "\nrun: {} {} {} {}",
                run.name,
                run.run_id,
                if run.success { "success" } else { "failure" },
                run.head_sha
            ));
        }
        out.push_str(&format!("\nactor: {}", self.actor));
        out.push_str(&format!("\ntool: {} {}", self.tool, self.tool_version));
        out.push_str(&format!("\ntimestamp: {}", self.timestamp));
        for name in &self.minted_with {
            out.push_str(&format!("\nminted-with: {name}"));
        }
        out
    }

    /// Parse a block. Strict: the header must be the first line,
    /// each scalar field must appear exactly once, and unknown keys
    /// are rejected — an unreadable attestation is a nonexistent
    /// attestation (R-TAG-2).
    pub fn parse(text: &str) -> Option<Attestation> {
        let mut lines = text.lines();
        if lines.next()? != "release-attestation:v1" {
            return None;
        }
        let mut att = Attestation {
            unit: String::new(),
            version: String::new(),
            commit: String::new(),
            gate: String::new(),
            runs: Vec::new(),
            actor: String::new(),
            tool: String::new(),
            tool_version: String::new(),
            timestamp: String::new(),
            minted_with: Vec::new(),
        };
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once(": ")?;
            match key {
                "unit" | "version" | "commit" | "gate" | "actor" | "timestamp" | "tool" => {
                    if !seen.insert(key) {
                        return None;
                    }
                    match key {
                        "unit" => att.unit = value.to_string(),
                        "version" => att.version = value.to_string(),
                        "commit" => att.commit = value.to_string(),
                        "gate" => att.gate = value.to_string(),
                        "actor" => att.actor = value.to_string(),
                        "timestamp" => att.timestamp = value.to_string(),
                        "tool" => {
                            let (tool, version) = value.split_once(' ')?;
                            att.tool = tool.to_string();
                            att.tool_version = version.to_string();
                        }
                        _ => unreachable!(),
                    }
                }
                "run" => {
                    let mut parts = value.split(' ');
                    let name = parts.next()?;
                    let run_id = parts.next()?;
                    let success = match parts.next()? {
                        "success" => true,
                        "failure" => false,
                        _ => return None,
                    };
                    let head_sha = parts.next()?;
                    if parts.next().is_some() {
                        return None;
                    }
                    att.runs.push(GateRun {
                        name: name.to_string(),
                        run_id: run_id.to_string(),
                        success,
                        head_sha: head_sha.to_string(),
                    });
                }
                "minted-with" => att.minted_with.push(value.to_string()),
                _ => return None,
            }
        }
        for required in [
            "unit",
            "version",
            "commit",
            "gate",
            "actor",
            "tool",
            "timestamp",
        ] {
            if !seen.contains(required) {
                return None;
            }
        }
        Some(att)
    }

    /// R-ATT-1 completeness: every required field present and
    /// well-formed (non-empty scalars, a parseable version, a
    /// full-SHA commit).
    pub fn is_complete(&self) -> bool {
        !self.unit.is_empty()
            && !self.gate.is_empty()
            && !self.actor.is_empty()
            && !self.tool.is_empty()
            && !self.tool_version.is_empty()
            && !self.timestamp.is_empty()
            && Version::parse(&self.version).is_some()
            && is_hex_sha(&self.commit, 40, 40)
    }
}

/// One tag in the record: its parsed name, the commit it points
/// at, whether it carries a complete `release-attestation:v1`
/// block that attests *this* tag (unit, version, and commit all
/// matching), and the sequence number of the deploy that minted it
/// (ledger order, §9 — the estate's deploy order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRecord {
    pub name: String,
    pub unit: String,
    pub version: Version,
    pub commit: String,
    pub attested: bool,
    pub attestation: Option<Attestation>,
    pub deploy_seq: u64,
}

impl TagRecord {
    /// Build a record entry from a tag name, its target commit,
    /// and its annotation text (if any). Returns `None` when the
    /// name is not a release tag at all (§4) — such tags are not
    /// part of the record.
    pub fn from_tag(
        name: &str,
        commit: &str,
        attestation_text: Option<&str>,
        deploy_seq: u64,
    ) -> Option<TagRecord> {
        let parsed = parse_tag_name(name)?;
        let attestation = attestation_text.and_then(Attestation::parse);
        let attested = match &attestation {
            Some(att) => {
                att.is_complete()
                    && att.unit == parsed.unit
                    && att.version == parsed.version.to_string()
                    && att.commit == commit
            }
            None => false,
        };
        Some(TagRecord {
            name: name.to_string(),
            unit: parsed.unit,
            version: parsed.version,
            commit: commit.to_string(),
            attested,
            attestation,
            deploy_seq,
        })
    }
}

/// One ledger entry (§9): mirrors one minted tag's attestation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub unit: String,
    pub version: String,
    pub commit: String,
    pub deploy_seq: u64,
}

/// The record the algebra is a pure function of: the estate's
/// release tags plus the release ledger. `deploy_seq` values order
/// deploys; a deploy's tags and ledger entries share its sequence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    pub tags: Vec<TagRecord>,
    pub ledger: Vec<LedgerEntry>,
}

impl Record {
    pub fn tag_named(&self, name: &str) -> Option<&TagRecord> {
        self.tags.iter().find(|t| t.name == name)
    }

    /// `lastClean(u)` (§5.1): the greatest clean version on the
    /// unit's line among **attested** tags (R-TAG-2 — an unattested
    /// tag is not a release tag, so the highest attested version
    /// wins even when a higher unattested tag exists).
    pub fn last_clean(&self, unit: &str) -> Option<CleanVersion> {
        self.tags
            .iter()
            .filter(|t| t.unit == unit && t.attested && t.version.is_clean())
            .map(|t| t.version.core)
            .max()
    }

    /// The greatest deploy sequence in the record (0 when empty).
    pub fn max_deploy_seq(&self) -> u64 {
        self.tags
            .iter()
            .map(|t| t.deploy_seq)
            .chain(self.ledger.iter().map(|e| e.deploy_seq))
            .max()
            .unwrap_or(0)
    }
}

/// A disagreement between the ledger and the tags, or inside a
/// deploy's tag set (§9, R-ATT-2, R-CON-2). On any disagreement the
/// tag wins; the disagreement is reported, never silently absorbed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disagreement {
    /// An attested tag with no mirroring ledger entry.
    LedgerMissing {
        unit: String,
        version: String,
        commit: String,
    },
    /// A ledger entry with no attested tag.
    LedgerExtra {
        unit: String,
        version: String,
        commit: String,
    },
    /// A repo tag whose attestation lists a unit tag that does not
    /// exist at the same commit.
    DanglingMintedWith { repo_tag: String, listed: String },
}

/// R-ATT-2 check: the multiset of (unit, version, commit) in the
/// ledger equals that of attested tags, modulo the disagreements
/// this function reports. Every mismatch is reported exactly once.
pub fn ledger_disagreements(record: &Record) -> Vec<Disagreement> {
    let mut counts: BTreeMap<(String, String, String), i64> = BTreeMap::new();
    for tag in record.tags.iter().filter(|t| t.attested) {
        *counts
            .entry((
                tag.unit.clone(),
                tag.version.to_string(),
                tag.commit.clone(),
            ))
            .or_default() += 1;
    }
    for entry in &record.ledger {
        *counts
            .entry((
                entry.unit.clone(),
                entry.version.clone(),
                entry.commit.clone(),
            ))
            .or_default() -= 1;
    }
    let mut out = Vec::new();
    for ((unit, version, commit), count) in counts {
        for _ in 0..count {
            out.push(Disagreement::LedgerMissing {
                unit: unit.clone(),
                version: version.clone(),
                commit: commit.clone(),
            });
        }
        for _ in 0..(-count) {
            out.push(Disagreement::LedgerExtra {
                unit: unit.clone(),
                version: version.clone(),
                commit: commit.clone(),
            });
        }
    }
    out
}

/// R-CON-2 check: every repo tag's annotated unit-tag list resolves
/// to existing tags at the same commit, or the gap is reported.
pub fn tag_set_disagreements(record: &Record) -> Vec<Disagreement> {
    let mut out = Vec::new();
    for tag in record
        .tags
        .iter()
        .filter(|t| t.attested && t.unit == REPO_UNIT)
    {
        if let Some(att) = &tag.attestation {
            for listed in &att.minted_with {
                let resolves = record
                    .tag_named(listed)
                    .is_some_and(|t| t.commit == tag.commit);
                if !resolves {
                    out.push(Disagreement::DanglingMintedWith {
                        repo_tag: tag.name.clone(),
                        listed: listed.clone(),
                    });
                }
            }
        }
    }
    out
}

/// A prerelease line key (§7.2): (unit, core, ref slug). Counters
/// are per line key — the unit counter and the repo counter are
/// independent (spec E3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineKey {
    pub unit: String,
    pub core: CleanVersion,
    pub refslug: String,
}

/// R-PRE-2, the build counter for the next mint on a line key,
/// computed from the existing tags and the ledger only (R-PRE-6):
/// no prior mint → 1; a deploy of any unit recorded after the
/// latest prior mint → prev + 1 (exactly one, however many
/// intervened, §13.6); otherwise (identical redeploy) → prev.
pub fn next_counter(record: &Record, key: &LineKey) -> u64 {
    let mut prev: u64 = 0;
    let mut prev_seq: u64 = 0;
    for tag in record
        .tags
        .iter()
        .filter(|t| t.attested && t.unit == key.unit)
    {
        if tag.version.core != key.core {
            continue;
        }
        let Some(counter) = tag.version.dev else {
            continue;
        };
        let Some(meta) = &tag.version.meta else {
            continue;
        };
        if meta.branch != key.refslug {
            continue;
        }
        if counter > prev || (counter == prev && tag.deploy_seq > prev_seq) {
            prev = counter;
            prev_seq = tag.deploy_seq;
        }
    }
    if prev == 0 {
        return 1;
    }
    let intervening = record.tags.iter().any(|t| t.deploy_seq > prev_seq)
        || record.ledger.iter().any(|e| e.deploy_seq > prev_seq);
    if intervening { prev + 1 } else { prev }
}

/// Deploy kinds (§6.1). Kind is derived from the deploy's ref and
/// target set, never merely asserted (R-KIND-1). `hotfix` and
/// `unit-release` are invocation styles of `Standard` (§13.4, §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeployKind {
    Full,
    Standard,
    Feature,
}

impl DeployKind {
    pub fn name(self) -> &'static str {
        match self {
            DeployKind::Full => "full",
            DeployKind::Standard => "standard",
            DeployKind::Feature => "feature",
        }
    }
}

/// The kind as invoked by the operator; mapped to its algebra kind
/// for the R-KIND-1 check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvokedKind {
    Full,
    Standard,
    Feature,
    Hotfix,
    UnitRelease,
}

impl InvokedKind {
    pub fn name(self) -> &'static str {
        match self {
            InvokedKind::Full => "full",
            InvokedKind::Standard => "standard",
            InvokedKind::Feature => "feature",
            InvokedKind::Hotfix => "hotfix",
            InvokedKind::UnitRelease => "unit-release",
        }
    }

    pub fn algebra_kind(self) -> DeployKind {
        match self {
            InvokedKind::Full => DeployKind::Full,
            InvokedKind::Standard | InvokedKind::Hotfix | InvokedKind::UnitRelease => {
                DeployKind::Standard
            }
            InvokedKind::Feature => DeployKind::Feature,
        }
    }
}

/// One unit's part in a deploy: its change-class inputs (R-BUMP-3)
/// and an optional operator-requested version, validated against
/// the exactly-next rule (R-BUMP-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitChange {
    pub unit: String,
    pub explicit_class: Option<ChangeClass>,
    pub metadata_classes: Option<Vec<ChangeClass>>,
    pub requested_version: Option<CleanVersion>,
}

/// A deploy's declared inputs (§5). Ancestry and gate verdicts are
/// inputs, not computations: the caller (deploy engine) reads them
/// from git and the gate; the core refuses on them (§11).
#[derive(Debug, Clone)]
pub struct DeployRequest {
    /// The ref deployed from; `main` for main deploys.
    pub ref_name: String,
    /// The deploy commit (full 40-hex SHA).
    pub commit: String,
    /// Whether the commit is reachable from `main`.
    pub commit_on_main: bool,
    /// Whether the gate is green for the exact commit.
    pub gate_green: bool,
    /// Gate identity for the attestation block.
    pub gate: String,
    /// Judged workflows for the attestation block.
    pub gate_runs: Vec<GateRun>,
    pub actor: String,
    /// §7.3 datetime (`YYYYMMDDTHHMMSSZ`) for build metadata.
    pub datetime: String,
    /// UTC timestamp for the attestation block.
    pub timestamp: String,
    /// Actions provenance: (run id, attempt).
    pub run: Option<(String, u64)>,
    pub invoked_kind: Option<InvokedKind>,
    /// Whether the target set is the full enrolled set (minus
    /// built-in exclusions) — half of the R-KIND-1 derivation.
    pub target_is_full_set: bool,
    /// The deploy's units: the *changed* units for a main deploy
    /// (R-BUMP-4), the deployed units for a feature deploy.
    pub units: Vec<UnitChange>,
    pub requested_repo_version: Option<CleanVersion>,
    pub mark_latest_opt_out: bool,
    /// The deploying tool's own derived version (attestation).
    pub tool_version: String,
    /// Units that carry a version file (R-BUMP-7); may include
    /// `repo`.
    pub version_file_units: BTreeSet<String>,
}

/// A `fleet release` / unit-release request (R-PRE-7, §11.2).
#[derive(Debug, Clone)]
pub struct ReleaseRequest {
    /// The prerelease tag to promote (repo prerelease for
    /// [`plan_release`], a unit prerelease for [`plan_unit_release`]).
    pub prerelease_tag: String,
    pub commit_on_main: bool,
    pub gate_green: bool,
    pub gate: String,
    pub gate_runs: Vec<GateRun>,
    pub actor: String,
    /// §7.3 datetime for any prerelease stage tags minted by a
    /// unit-release (ref slug is `main` there).
    pub datetime: String,
    pub timestamp: String,
    pub run: Option<(String, u64)>,
    pub mark_latest_opt_out: bool,
    /// The artifact's self-reported version, when the caller read
    /// one (design §4 item 10); must equal the promoted core.
    pub artifact_self_report: Option<String>,
    pub tool_version: String,
    pub version_file_units: BTreeSet<String>,
}

/// One tag a plan will mint (or found already minted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTag {
    pub name: String,
    pub unit: String,
    pub version: Version,
    pub commit: String,
    pub attestation: Attestation,
    /// R-BUMP-7: for a clean tag of a unit carrying a version file,
    /// the bare-semver contents the deploy commit sets the file to.
    pub version_file_contents: Option<String>,
}

/// The output of a planning function: the tags to mint, the tags
/// already standing (idempotent redeploy / roll-forward, R-CON-2 /
/// R-CON-3), the latest marking (a pointer, never a version fact,
/// R-ORD-4), and the deploy sequence to record on publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployPlan {
    pub kind: DeployKind,
    pub minted: Vec<PlannedTag>,
    pub existing: Vec<PlannedTag>,
    pub mark_latest: bool,
    pub latest_version: Option<CleanVersion>,
    pub deploy_seq: u64,
}

impl DeployPlan {
    /// Every tag the deploy stands behind, minted and existing.
    pub fn all_tags(&self) -> impl Iterator<Item = &PlannedTag> {
        self.minted.iter().chain(self.existing.iter())
    }
}

fn planned_from_record(tag: &TagRecord) -> PlannedTag {
    PlannedTag {
        name: tag.name.clone(),
        unit: tag.unit.clone(),
        version: tag.version.clone(),
        commit: tag.commit.clone(),
        attestation: tag.attestation.clone().unwrap_or(Attestation {
            unit: tag.unit.clone(),
            version: tag.version.to_string(),
            commit: tag.commit.clone(),
            gate: String::new(),
            runs: Vec::new(),
            actor: String::new(),
            tool: "fleet".to_string(),
            tool_version: String::new(),
            timestamp: String::new(),
            minted_with: Vec::new(),
        }),
        version_file_contents: None,
    }
}

/// R-KIND-1: the kind is derived from (ref, target set).
fn derive_kind(req: &DeployRequest) -> DeployKind {
    if req.ref_name != "main" {
        DeployKind::Feature
    } else if req.target_is_full_set {
        DeployKind::Full
    } else {
        DeployKind::Standard
    }
}

fn check_invoked_kind(req: &DeployRequest, derived: DeployKind) -> Result<(), Refusal> {
    if let Some(invoked) = req.invoked_kind {
        if invoked.algebra_kind() != derived {
            return Err(Refusal::KindMismatch {
                invoked: invoked.name(),
                derived: derived.name(),
            });
        }
    }
    Ok(())
}

fn make_attestation(
    unit: &str,
    version: &Version,
    commit: &str,
    gate: &str,
    gate_runs: &[GateRun],
    actor: &str,
    tool_version: &str,
    timestamp: &str,
    minted_with: Vec<String>,
) -> Attestation {
    Attestation {
        unit: unit.to_string(),
        version: version.to_string(),
        commit: commit.to_string(),
        gate: gate.to_string(),
        runs: gate_runs.to_vec(),
        actor: actor.to_string(),
        tool: "fleet".to_string(),
        tool_version: tool_version.to_string(),
        timestamp: timestamp.to_string(),
        minted_with,
    }
}

/// Partition planned tags against the record: a name taken by a
/// different commit refuses (§11.3); a name already standing at
/// the same commit is `existing` (roll-forward, R-CON-2).
fn partition_existing(
    record: &Record,
    planned: Vec<PlannedTag>,
) -> Result<(Vec<PlannedTag>, Vec<PlannedTag>), Refusal> {
    let mut minted = Vec::new();
    let mut existing = Vec::new();
    for tag in planned {
        match record.tag_named(&tag.name) {
            Some(standing) if standing.commit != tag.commit => {
                return Err(Refusal::TagTakenByDifferentCommit { name: tag.name });
            }
            Some(_) => existing.push(tag),
            None => minted.push(tag),
        }
    }
    Ok((minted, existing))
}

/// Plan a deploy (§5, §6, §7.2). Pure: the same (record, registry,
/// request) always yields the same plan or the same refusal.
pub fn plan_deploy(
    record: &Record,
    registered: &BTreeSet<String>,
    req: &DeployRequest,
) -> Result<DeployPlan, Refusal> {
    if !is_hex_sha(&req.commit, 40, 40) {
        return Err(Refusal::InvalidInput(
            "deploy commit must be a full 40-hex SHA",
        ));
    }
    if !valid_datetime(&req.datetime) {
        return Err(Refusal::InvalidInput(
            "datetime must be UTC YYYYMMDDTHHMMSSZ",
        ));
    }
    let refslug = slugify(&req.ref_name)?;
    let actor_slug = slugify(&req.actor)?;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for change in &req.units {
        if !valid_unit_name(&change.unit) {
            return Err(Refusal::InvalidInput(
                "unit name violates the registry grammar",
            ));
        }
        if change.unit != REPO_UNIT && !registered.contains(&change.unit) {
            return Err(Refusal::UnknownUnit(change.unit.clone()));
        }
        if !seen.insert(change.unit.as_str()) {
            return Err(Refusal::DuplicateUnit(change.unit.clone()));
        }
    }
    let kind = derive_kind(req);
    check_invoked_kind(req, kind)?;
    if !req.gate_green {
        return Err(Refusal::GateNotGreen);
    }
    if kind != DeployKind::Feature && !req.commit_on_main {
        return Err(Refusal::NotOnMain);
    }

    // Cores (§5.2, §5.3, R-PRE-1).
    let repo_last = record.last_clean(REPO_UNIT);
    let repo_clean_core = match repo_last {
        None => CleanVersion::INITIAL,
        Some(v) => {
            if kind == DeployKind::Full {
                v.bump_minor()
            } else {
                v.bump_patch()
            }
        }
    };
    let repo_pre_core = if kind == DeployKind::Feature {
        repo_last
            .map(|v| v.bump_patch())
            .unwrap_or(CleanVersion::INITIAL)
    } else {
        repo_clean_core
    };
    let mut unit_cores: Vec<(String, CleanVersion)> = Vec::new();
    for change in &req.units {
        let class = classify_change(change.explicit_class, change.metadata_classes.as_deref());
        let core = next_version(record.last_clean(&change.unit), class);
        if let Some(requested) = change.requested_version {
            if requested != core {
                return Err(Refusal::NotExactlyNext {
                    unit: change.unit.clone(),
                    expected: core.to_string(),
                    requested: requested.to_string(),
                });
            }
        }
        unit_cores.push((change.unit.clone(), core));
    }
    if let Some(requested) = req.requested_repo_version {
        let expected = if kind == DeployKind::Feature {
            None
        } else {
            Some(repo_clean_core)
        };
        if Some(requested) != expected {
            return Err(Refusal::NotExactlyNext {
                unit: REPO_UNIT.to_string(),
                expected: expected.map(|v| v.to_string()).unwrap_or_default(),
                requested: requested.to_string(),
            });
        }
    }

    // R-CON-3: an identical redeploy (same commit, same unit set
    // and cores, the record's latest deploy, so nothing intervened)
    // mints nothing and returns the standing tag set.
    if let Some(plan) = find_redeploy(record, req, kind, repo_pre_core, &unit_cores, &refslug) {
        return Ok(plan);
    }

    let meta = BuildMeta {
        branch: refslug.clone(),
        sha: req.commit.clone(),
        actor: actor_slug,
        datetime: req.datetime.clone(),
        run: req.run.as_ref().map(|(id, _)| id.clone()),
        attempt: req.run.as_ref().map(|(_, attempt)| *attempt),
        dirty: false,
    };

    // Prerelease stage (§7.2): repo + every unit, minted first.
    let mut pre_names: Vec<(String, String)> = Vec::new(); // (unit, tag name)
    let mut planned: Vec<PlannedTag> = Vec::new();
    let mut pre_cores: Vec<(String, CleanVersion)> = vec![(REPO_UNIT.to_string(), repo_pre_core)];
    pre_cores.extend(unit_cores.iter().cloned());
    for (unit, core) in &pre_cores {
        let key = LineKey {
            unit: unit.clone(),
            core: *core,
            refslug: refslug.clone(),
        };
        let counter = next_counter(record, &key);
        let version = Version {
            core: *core,
            dev: Some(counter),
            meta: Some(meta.clone()),
            raw_meta: None,
        };
        pre_names.push((unit.clone(), tag_name(unit, &version)));
        planned.push(PlannedTag {
            name: tag_name(unit, &version),
            unit: unit.clone(),
            version,
            commit: req.commit.clone(),
            attestation: Attestation {
                unit: String::new(),
                version: String::new(),
                commit: String::new(),
                gate: String::new(),
                runs: Vec::new(),
                actor: String::new(),
                tool: String::new(),
                tool_version: String::new(),
                timestamp: String::new(),
                minted_with: Vec::new(),
            },
            version_file_contents: None,
        });
    }
    let unit_pre_names: Vec<String> = pre_names
        .iter()
        .filter(|(unit, _)| unit != REPO_UNIT)
        .map(|(_, name)| name.clone())
        .collect();
    for tag in planned.iter_mut() {
        let minted_with = if tag.unit == REPO_UNIT {
            unit_pre_names.clone()
        } else {
            Vec::new()
        };
        tag.attestation = make_attestation(
            &tag.unit,
            &tag.version,
            &req.commit,
            &req.gate,
            &req.gate_runs,
            &req.actor,
            &req.tool_version,
            &req.timestamp,
            minted_with,
        );
    }

    // Clean stage (main deploys only; R-BUMP-2 bars clean tags on
    // feature deploys).
    let mut mark_latest = false;
    let mut latest_version = None;
    if kind != DeployKind::Feature {
        let mut unit_clean_names: Vec<String> = Vec::new();
        for (unit, core) in &unit_cores {
            let version = Version::clean(*core);
            let name = tag_name(unit, &version);
            unit_clean_names.push(name.clone());
            planned.push(PlannedTag {
                name,
                unit: unit.clone(),
                version,
                commit: req.commit.clone(),
                attestation: make_attestation(
                    unit,
                    &Version::clean(*core),
                    &req.commit,
                    &req.gate,
                    &req.gate_runs,
                    &req.actor,
                    &req.tool_version,
                    &req.timestamp,
                    Vec::new(),
                ),
                version_file_contents: if req.version_file_units.contains(unit) {
                    Some(core.to_string())
                } else {
                    None
                },
            });
        }
        let repo_version = Version::clean(repo_clean_core);
        planned.push(PlannedTag {
            name: tag_name(REPO_UNIT, &repo_version),
            unit: REPO_UNIT.to_string(),
            version: repo_version.clone(),
            commit: req.commit.clone(),
            attestation: make_attestation(
                REPO_UNIT,
                &repo_version,
                &req.commit,
                &req.gate,
                &req.gate_runs,
                &req.actor,
                &req.tool_version,
                &req.timestamp,
                unit_clean_names,
            ),
            version_file_contents: if req.version_file_units.contains(REPO_UNIT) {
                Some(repo_clean_core.to_string())
            } else {
                None
            },
        });
        mark_latest = !req.mark_latest_opt_out;
        latest_version = Some(repo_clean_core);
    }

    let (minted, existing) = partition_existing(record, planned)?;
    Ok(DeployPlan {
        kind,
        minted,
        existing,
        mark_latest,
        latest_version,
        deploy_seq: record.max_deploy_seq() + 1,
    })
}

/// R-CON-3 redeploy detection: the record's latest deploy (highest
/// deploy_seq — so by construction no deploy intervened) minted
/// tags at this commit with the same unit set and cores this
/// request computes. Returns the standing set as the plan.
fn find_redeploy(
    record: &Record,
    req: &DeployRequest,
    kind: DeployKind,
    repo_pre_core: CleanVersion,
    unit_cores: &[(String, CleanVersion)],
    refslug: &str,
) -> Option<DeployPlan> {
    let last_seq = record.max_deploy_seq();
    if last_seq == 0 {
        return None;
    }
    let prior: Vec<&TagRecord> = record
        .tags
        .iter()
        .filter(|t| t.deploy_seq == last_seq)
        .collect();
    if prior.is_empty() || !prior.iter().all(|t| t.attested && t.commit == req.commit) {
        return None;
    }
    let existing: Vec<PlannedTag> = prior.iter().map(|t| planned_from_record(t)).collect();
    match kind {
        DeployKind::Feature => {
            let mut want: BTreeSet<(String, CleanVersion, String)> = BTreeSet::new();
            want.insert((REPO_UNIT.to_string(), repo_pre_core, refslug.to_string()));
            for (unit, core) in unit_cores {
                want.insert((unit.clone(), *core, refslug.to_string()));
            }
            let mut got: BTreeSet<(String, CleanVersion, String)> = BTreeSet::new();
            for tag in &prior {
                let meta = tag.version.meta.as_ref()?;
                if tag.version.dev.is_none() {
                    return None;
                }
                got.insert((tag.unit.clone(), tag.version.core, meta.branch.clone()));
            }
            if got != want {
                return None;
            }
            Some(DeployPlan {
                kind,
                minted: Vec::new(),
                existing,
                mark_latest: false,
                latest_version: None,
                deploy_seq: last_seq,
            })
        }
        DeployKind::Full | DeployKind::Standard => {
            let prior_clean_units: BTreeSet<&str> = prior
                .iter()
                .filter(|t| t.version.is_clean())
                .map(|t| t.unit.as_str())
                .collect();
            let mut want_units: BTreeSet<&str> =
                unit_cores.iter().map(|(u, _)| u.as_str()).collect();
            want_units.insert(REPO_UNIT);
            if prior_clean_units != want_units {
                return None;
            }
            Some(DeployPlan {
                kind,
                minted: Vec::new(),
                existing,
                mark_latest: !req.mark_latest_opt_out,
                latest_version: record.last_clean(REPO_UNIT),
                deploy_seq: last_seq,
            })
        }
    }
}

/// Publish a plan (R-CON-1): tags are the commit point. Every
/// minted tag is revalidated against the record as it now stands —
/// a name taken by a different commit, or a clean version no
/// longer exactly-next, refuses the whole publication and the
/// input record stands unchanged (the deploy aborts having minted
/// nothing, re-reads, recomputes, and retries). On success the
/// returned record carries the new tags and their mirroring
/// ledger entries (R-ATT-2) under the plan's deploy sequence.
pub fn publish(record: &Record, plan: &DeployPlan) -> Result<Record, Refusal> {
    let mut out = record.clone();
    // Revalidation reads the record as it stands at publish time,
    // never the partially built output: this plan's own mints are
    // not an intervening deploy for its own counters (R-PRE-2's
    // `intervening` runs up to *this* deploy), and a plan mints at
    // most one clean tag per unit, so exactly-next is judged
    // against the same state the planner saw — advanced by any
    // competing publication in between, which is what refuses.
    let mut planned_names: Vec<(&str, &str)> = Vec::new();
    for planned in &plan.minted {
        if let Some(standing) = record.tag_named(&planned.name) {
            if standing.commit != planned.commit {
                return Err(Refusal::TagTakenByDifferentCommit {
                    name: planned.name.clone(),
                });
            }
            continue;
        }
        if let Some((_, commit)) = planned_names
            .iter()
            .find(|(name, _)| *name == planned.name.as_str())
        {
            if *commit != planned.commit.as_str() {
                return Err(Refusal::TagTakenByDifferentCommit {
                    name: planned.name.clone(),
                });
            }
            continue;
        }
        planned_names.push((planned.name.as_str(), planned.commit.as_str()));
        if planned.version.dev.is_none() && planned.version.meta.is_none() {
            // Clean tag: revalidate exactly-next against the
            // record as it stands now.
            let last = record.last_clean(&planned.unit);
            let ok = match last {
                None => planned.version.core == CleanVersion::INITIAL,
                Some(l) => {
                    planned.version.core == l.bump_minor() || planned.version.core == l.bump_patch()
                }
            };
            if !ok {
                return Err(Refusal::NotExactlyNext {
                    unit: planned.unit.clone(),
                    expected: next_version(last, ChangeClass::Fix).to_string(),
                    requested: planned.version.core.to_string(),
                });
            }
        } else if let Some(counter) = planned.version.dev {
            // Prerelease tag: revalidate the counter (an
            // intervening publication since planning refuses).
            if let Some(meta) = &planned.version.meta {
                let key = LineKey {
                    unit: planned.unit.clone(),
                    core: planned.version.core,
                    refslug: meta.branch.clone(),
                };
                if next_counter(record, &key) != counter {
                    return Err(Refusal::NotExactlyNext {
                        unit: planned.unit.clone(),
                        expected: format!("counter {}", next_counter(record, &key)),
                        requested: format!("counter {counter}"),
                    });
                }
            }
        }
        out.tags.push(TagRecord {
            name: planned.name.clone(),
            unit: planned.unit.clone(),
            version: planned.version.clone(),
            commit: planned.commit.clone(),
            attested: true,
            attestation: Some(planned.attestation.clone()),
            deploy_seq: plan.deploy_seq,
        });
        out.ledger.push(LedgerEntry {
            unit: planned.unit.clone(),
            version: planned.version.to_string(),
            commit: planned.commit.clone(),
            deploy_seq: plan.deploy_seq,
        });
    }
    Ok(out)
}

/// Shared fail-closed preconditions for release planning (§11).
fn check_release_preconditions(
    record: &Record,
    req: &ReleaseRequest,
    want_unit: Option<&str>,
) -> Result<TagRecord, Refusal> {
    let tag = record
        .tag_named(&req.prerelease_tag)
        .ok_or_else(|| Refusal::NoSuchTag {
            name: req.prerelease_tag.clone(),
        })?;
    if let Some(unit) = want_unit {
        if tag.unit != unit {
            return Err(Refusal::InvalidInput(
                "release entry point does not match the prerelease tag's unit",
            ));
        }
    }
    if tag.version.dev.is_none() {
        return Err(Refusal::NotAPrerelease {
            name: req.prerelease_tag.clone(),
        });
    }
    if !tag.attested {
        return Err(Refusal::UnattestedSource {
            name: req.prerelease_tag.clone(),
        });
    }
    if tag.version.is_dirty() {
        return Err(Refusal::DirtyArtifact);
    }
    if !req.commit_on_main {
        return Err(Refusal::NotOnMain);
    }
    if !req.gate_green {
        return Err(Refusal::GateNotGreen);
    }
    if let Some(reported) = &req.artifact_self_report {
        if reported != &tag.version.core.to_string() {
            return Err(Refusal::SelfReportMismatch {
                expected: tag.version.core.to_string(),
                reported: reported.clone(),
            });
        }
    }
    Ok(tag.clone())
}

/// Is `core` an acceptable next clean version for `unit` at
/// release time (R-BUMP-5 exactly-next, either bump — the class
/// was fixed when the prerelease was minted)?
fn release_core_is_next(record: &Record, unit: &str, core: CleanVersion) -> bool {
    match record.last_clean(unit) {
        None => core == CleanVersion::INITIAL,
        Some(last) => core == last.bump_minor() || core == last.bump_patch(),
    }
}

/// R-PRE-7 promotion: `fleet release` accepts a minted prerelease
/// **repo** version and mints, at the prerelease tag's commit, the
/// clean repo tag equal to its core and — for every unit prerelease
/// minted by the same deploy, as listed in the repo prerelease's
/// attestation — the clean unit tag equal to that prerelease's
/// core. All preconditions fail closed (§11).
pub fn plan_release(record: &Record, req: &ReleaseRequest) -> Result<DeployPlan, Refusal> {
    let source = check_release_preconditions(record, req, Some(REPO_UNIT))?;
    let commit = source.commit.clone();
    let attestation = source
        .attestation
        .clone()
        .ok_or(Refusal::UnattestedSource {
            name: req.prerelease_tag.clone(),
        })?;

    let mut lines: Vec<(String, CleanVersion)> = vec![(REPO_UNIT.to_string(), source.version.core)];
    for listed in &attestation.minted_with {
        let unit_tag = record.tag_named(listed).ok_or(Refusal::UnattestedSource {
            name: listed.clone(),
        })?;
        if !unit_tag.attested || unit_tag.commit != commit || unit_tag.version.dev.is_none() {
            return Err(Refusal::UnattestedSource {
                name: listed.clone(),
            });
        }
        lines.push((unit_tag.unit.clone(), unit_tag.version.core));
    }
    for (unit, core) in &lines {
        let name = tag_name(unit, &Version::clean(*core));
        match record.tag_named(&name) {
            Some(standing) if standing.commit != commit => {
                return Err(Refusal::TagTakenByDifferentCommit { name });
            }
            Some(_) => {}
            None => {
                if !release_core_is_next(record, unit, *core) {
                    return Err(Refusal::NotExactlyNext {
                        unit: unit.clone(),
                        expected: next_version(record.last_clean(unit), ChangeClass::Fix)
                            .to_string(),
                        requested: core.to_string(),
                    });
                }
            }
        }
    }

    let unit_clean_names: Vec<String> = lines
        .iter()
        .filter(|(unit, _)| unit != REPO_UNIT)
        .map(|(unit, core)| tag_name(unit, &Version::clean(*core)))
        .collect();
    let mut planned: Vec<PlannedTag> = Vec::new();
    for (unit, core) in &lines {
        let version = Version::clean(*core);
        planned.push(PlannedTag {
            name: tag_name(unit, &version),
            unit: unit.clone(),
            version: version.clone(),
            commit: commit.clone(),
            attestation: make_attestation(
                unit,
                &version,
                &commit,
                &req.gate,
                &req.gate_runs,
                &req.actor,
                &req.tool_version,
                &req.timestamp,
                if unit == REPO_UNIT {
                    unit_clean_names.clone()
                } else {
                    Vec::new()
                },
            ),
            version_file_contents: if req.version_file_units.contains(unit) {
                Some(core.to_string())
            } else {
                None
            },
        });
    }
    let (minted, existing) = partition_existing(record, planned)?;
    Ok(DeployPlan {
        kind: DeployKind::Standard,
        minted,
        existing,
        mark_latest: !req.mark_latest_opt_out,
        latest_version: Some(source.version.core),
        deploy_seq: record.max_deploy_seq() + 1,
    })
}

/// Unit-only release (§6.1 `unit-release`, §11.2): promotes one
/// unit's prerelease — the unit's clean tag at its core — and still
/// bumps the repo line (patch) with the repo tag at the same
/// commit; there is no deploy so small that the repo record does
/// not move. Per the §6.2 effect table it also runs the prerelease
/// stage for the two minted cores on line key refslug `main`.
pub fn plan_unit_release(record: &Record, req: &ReleaseRequest) -> Result<DeployPlan, Refusal> {
    let source = check_release_preconditions(record, req, None)?;
    if source.unit == REPO_UNIT {
        return Err(Refusal::InvalidInput(
            "unit-release takes a unit prerelease; use plan_release for the repo prerelease",
        ));
    }
    if !valid_datetime(&req.datetime) {
        return Err(Refusal::InvalidInput(
            "datetime must be UTC YYYYMMDDTHHMMSSZ",
        ));
    }
    let commit = source.commit.clone();
    let unit = source.unit.clone();
    let unit_core = source.version.core;

    let unit_clean_name = tag_name(&unit, &Version::clean(unit_core));
    match record.tag_named(&unit_clean_name) {
        Some(standing) if standing.commit != commit => {
            return Err(Refusal::TagTakenByDifferentCommit {
                name: unit_clean_name,
            });
        }
        Some(_) => {}
        None => {
            if !release_core_is_next(record, &unit, unit_core) {
                return Err(Refusal::NotExactlyNext {
                    unit: unit.clone(),
                    expected: next_version(record.last_clean(&unit), ChangeClass::Fix).to_string(),
                    requested: unit_core.to_string(),
                });
            }
        }
    }
    let repo_core = record
        .last_clean(REPO_UNIT)
        .map(|v| v.bump_patch())
        .unwrap_or(CleanVersion::INITIAL);
    let repo_clean_name = tag_name(REPO_UNIT, &Version::clean(repo_core));
    if let Some(standing) = record.tag_named(&repo_clean_name) {
        if standing.commit != commit {
            return Err(Refusal::TagTakenByDifferentCommit {
                name: repo_clean_name,
            });
        }
    }

    let meta = BuildMeta {
        branch: "main".to_string(),
        sha: commit.clone(),
        actor: slugify(&req.actor)?,
        datetime: req.datetime.clone(),
        run: req.run.as_ref().map(|(id, _)| id.clone()),
        attempt: req.run.as_ref().map(|(_, attempt)| *attempt),
        dirty: false,
    };
    let mut planned: Vec<PlannedTag> = Vec::new();
    // Prerelease stage (§6.2): repo + the released unit, cores =
    // the clean versions this release mints, refslug `main`.
    let mut unit_pre_name = String::new();
    for (u, core) in [
        (unit.clone(), unit_core),
        (REPO_UNIT.to_string(), repo_core),
    ] {
        let key = LineKey {
            unit: u.clone(),
            core,
            refslug: "main".to_string(),
        };
        let version = Version {
            core,
            dev: Some(next_counter(record, &key)),
            meta: Some(meta.clone()),
            raw_meta: None,
        };
        let name = tag_name(&u, &version);
        if u == unit {
            unit_pre_name = name.clone();
        }
        planned.push(PlannedTag {
            name,
            unit: u.clone(),
            version,
            commit: commit.clone(),
            attestation: Attestation {
                unit: String::new(),
                version: String::new(),
                commit: String::new(),
                gate: String::new(),
                runs: Vec::new(),
                actor: String::new(),
                tool: String::new(),
                tool_version: String::new(),
                timestamp: String::new(),
                minted_with: Vec::new(),
            },
            version_file_contents: None,
        });
    }
    for tag in planned.iter_mut() {
        let minted_with = if tag.unit == REPO_UNIT {
            vec![unit_pre_name.clone()]
        } else {
            Vec::new()
        };
        let version = tag.version.clone();
        tag.attestation = make_attestation(
            &tag.unit,
            &version,
            &commit,
            &req.gate,
            &req.gate_runs,
            &req.actor,
            &req.tool_version,
            &req.timestamp,
            minted_with,
        );
    }
    // Clean tags.
    for (u, core, minted_with) in [
        (unit.clone(), unit_core, Vec::new()),
        (
            REPO_UNIT.to_string(),
            repo_core,
            vec![unit_clean_name.clone()],
        ),
    ] {
        let version = Version::clean(core);
        planned.push(PlannedTag {
            name: tag_name(&u, &version),
            unit: u.clone(),
            version: version.clone(),
            commit: commit.clone(),
            attestation: make_attestation(
                &u,
                &version,
                &commit,
                &req.gate,
                &req.gate_runs,
                &req.actor,
                &req.tool_version,
                &req.timestamp,
                minted_with,
            ),
            version_file_contents: if req.version_file_units.contains(&u) {
                Some(core.to_string())
            } else {
                None
            },
        });
    }
    let (minted, existing) = partition_existing(record, planned)?;
    Ok(DeployPlan {
        kind: DeployKind::Standard,
        minted,
        existing,
        mark_latest: !req.mark_latest_opt_out,
        latest_version: Some(repo_core),
        deploy_seq: record.max_deploy_seq() + 1,
    })
}

#[cfg(test)]
mod tests;
