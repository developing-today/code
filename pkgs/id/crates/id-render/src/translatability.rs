//! Data-driven component translatability catalogue (`IDEA-0532`, Track D §1.2).
//!
//! Records the per-component, per-platform lowering contract across all 39
//! portable `semantic/1` element kinds and all 7 canonical target platform
//! families (`39 × 7 = 273` cells).
//!
//! Two `IDEA-0532` invariants hold by construction and are audited by
//! [`validate_catalogue`]:
//!
//! 1. **Translatability is a per-component property with a named degradation,
//!    never a boolean:** every cell carries a [`FidelityGrade`] (`Native`,
//!    `StructuredDegradation`, `TextFallback`, or `LinkBridge`).
//! 2. **A degradation is part of the component's contract, not the platform's
//!    improvisation:** every cell whose grade is not [`FidelityGrade::Native`]
//!    declares a non-empty named degradation contract describing what the
//!    target lowerers ([`crate::lower_semantic`], [`crate::web_table`],
//!    [`crate::native_table`], [`crate::gui_table`]) actually emit, and every
//!    `Native` cell carries `None`.
//!
//! Per `#5855` invariant 6 ("tables are data"), [`CATALOGUE`] is pure static
//! data with zero external dependencies.

use std::collections::BTreeSet;
use std::fmt;

use crate::vocabulary::{self, NON_PORTABLE_KINDS, REGISTRY};

/// Number of canonical portable `semantic/1` element kinds in [`CATALOGUE`].
pub const PORTABLE_KIND_COUNT: usize = 39;

/// Total `(component kind, platform family)` cells in [`CATALOGUE`] (`39 × 7`).
pub const TOTAL_CELL_COUNT: usize = PORTABLE_KIND_COUNT * PlatformFamily::COUNT;

/// Canonical target platform family in the `id` component translatability
/// catalogue (`IDEA-0532`, Track D §1.2).
///
/// Note: Telnet/SSH streams (`TTY`) dispatch dynamically to
/// [`Self::TerminalTui`] in raw/ANSI mode or [`Self::PlainStdio`] in line/text
/// mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlatformFamily {
    /// Zero-WASM semantic `HTML5` + `ARIA` + form `POST` (`lower_semantic_html`, `id-platform-html`).
    WebHtml,
    /// Browser `WASM` interactive shell (`roc-web-wasm`, Shadow DOM + `WasmSessionPool`).
    Wasm,
    /// Native OS-standard controls (`#5852` `native_table`) and custom-GUI overrides (`#5853` `gui_table`).
    NativeGui,
    /// Interactive `ANSI`/box-drawing terminal UI (`lower_semantic_terminal(ansi = true)`, `id-tui-shell`).
    TerminalTui,
    /// Strictly escape-free plain line/stdio (`lower_semantic_terminal(ansi = false)`, zero `0x1B` bytes).
    PlainStdio,
    /// Gemini protocol (`text/gemini`, `lower_semantic_gemini`, status `10`/`11` input prompts).
    Gemini,
    /// `RFC 1436` Gopher protocol (`lower_semantic_gopher`, `i`/`0`/`1`/`7`/`h`/`I`/`g` menu lines).
    Gopher,
}

impl PlatformFamily {
    /// Number of canonical platform families.
    pub const COUNT: usize = 7;

    /// All 7 canonical platform families in [`CATALOGUE`] column order.
    pub const ALL: [Self; Self::COUNT] = [
        Self::WebHtml,
        Self::Wasm,
        Self::NativeGui,
        Self::TerminalTui,
        Self::PlainStdio,
        Self::Gemini,
        Self::Gopher,
    ];

    /// Zero-based column index into [`ComponentTranslatability::cells`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::WebHtml => 0,
            Self::Wasm => 1,
            Self::NativeGui => 2,
            Self::TerminalTui => 3,
            Self::PlainStdio => 4,
            Self::Gemini => 5,
            Self::Gopher => 6,
        }
    }

    /// Stable kebab-case identifier (e.g. `"web-html"`, `"plain-stdio"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebHtml => "web-html",
            Self::Wasm => "wasm",
            Self::NativeGui => "native-gui",
            Self::TerminalTui => "terminal-tui",
            Self::PlainStdio => "plain-stdio",
            Self::Gemini => "gemini",
            Self::Gopher => "gopher",
        }
    }

    /// Parses a canonical kebab-case platform family identifier.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "web-html" => Some(Self::WebHtml),
            "wasm" => Some(Self::Wasm),
            "native-gui" => Some(Self::NativeGui),
            "terminal-tui" => Some(Self::TerminalTui),
            "plain-stdio" => Some(Self::PlainStdio),
            "gemini" => Some(Self::Gemini),
            "gopher" => Some(Self::Gopher),
            _ => None,
        }
    }

    /// Maps any `BuiltinSurface` canonical name, `app.toml` platform alias,
    /// or native presenter (`bevy`, `godot`, `android`, `hw_shell`, `egui`,
    /// `iced`, `slint`) onto its canonical [`PlatformFamily`].
    #[must_use]
    pub fn from_surface_alias(raw: &str) -> Option<Self> {
        match raw.trim() {
            "web-html" | "web_html" | "roc-html" => Some(Self::WebHtml),
            "wasm" | "web_wasm" | "roc-web-wasm" => Some(Self::Wasm),
            "native-gui"
            | "bevy"
            | "id-bevy-presenter"
            | "godot"
            | "id-godot-presenter"
            | "android"
            | "id-android-launchpad"
            | "roc-egui"
            | "roc-iced"
            | "roc-slint"
            | "world_session"
            | "roc-world" => Some(Self::NativeGui),
            "terminal-tui" | "cli_terminal" | "roc-ssh" | "roc-telnet" | "hw_shell"
            | "id-hw-shell" => Some(Self::TerminalTui),
            "plain-stdio" | "roc-stdio" => Some(Self::PlainStdio),
            "gemini" | "roc-gemini" => Some(Self::Gemini),
            "gopher" | "roc-gopher" => Some(Self::Gopher),
            _ => None,
        }
    }

    /// Known surface/presenter aliases that lower using this family's rules.
    #[must_use]
    pub const fn surface_aliases(self) -> &'static [&'static str] {
        match self {
            Self::WebHtml => &["web_html", "roc-html"],
            Self::Wasm => &["web_wasm", "roc-web-wasm"],
            Self::NativeGui => &[
                "world_session",
                "roc-world",
                "bevy",
                "id-bevy-presenter",
                "godot",
                "id-godot-presenter",
                "android",
                "id-android-launchpad",
                "roc-egui",
                "roc-iced",
                "roc-slint",
            ],
            Self::TerminalTui => &[
                "cli_terminal",
                "roc-ssh",
                "roc-telnet",
                "hw_shell",
                "id-hw-shell",
            ],
            Self::PlainStdio => &["roc-stdio"],
            Self::Gemini => &["roc-gemini"],
            Self::Gopher => &["roc-gopher"],
        }
    }
}

impl fmt::Display for PlatformFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Translatability fidelity grade for one `(component kind, platform family)` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FidelityGrade {
    /// Direct first-class representation preserving full component affordance without degradation.
    Native,
    /// Deterministic structure-preserving lowering contract (no content or action loss).
    StructuredDegradation,
    /// Escape-free plain-text/`ASCII` convention preserving semantic text and `alt`/label metadata.
    TextFallback,
    /// First-class navigable link, selector, or prompt route bridging media/input/embeds.
    LinkBridge,
}

impl FidelityGrade {
    /// All four fidelity grades in descending fidelity order.
    pub const ALL: [Self; 4] = [
        Self::Native,
        Self::StructuredDegradation,
        Self::TextFallback,
        Self::LinkBridge,
    ];

    /// Stable kebab-case identifier (`"native"`, `"structured-degradation"`,
    /// `"text-fallback"`, `"link-bridge"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::StructuredDegradation => "structured-degradation",
            Self::TextFallback => "text-fallback",
            Self::LinkBridge => "link-bridge",
        }
    }

    /// Returns `true` iff this grade is [`Self::Native`].
    #[must_use]
    pub const fn is_native(self) -> bool {
        matches!(self, Self::Native)
    }

    /// Returns `true` iff this grade requires a non-empty named degradation contract.
    #[must_use]
    pub const fn requires_degradation_contract(self) -> bool {
        !self.is_native()
    }
}

impl fmt::Display for FidelityGrade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One `(platform, grade, degradation_contract)` cell in the `39 × 7` catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformFidelity {
    /// Target platform family.
    pub platform: PlatformFamily,
    /// Fidelity grade on `platform`.
    pub grade: FidelityGrade,
    /// Explicit named degradation contract; `None` iff `grade == FidelityGrade::Native`.
    pub degradation_contract: Option<&'static str>,
}

/// Complete 7-platform translatability row for one portable component kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentTranslatability {
    /// Canonical portable element kind name (matches [`REGISTRY`] and `ALLOWED_SEMANTIC_KINDS`).
    pub kind: &'static str,
    /// Per-platform fidelity cells in [`PlatformFamily::ALL`] column order.
    pub cells: [PlatformFidelity; PlatformFamily::COUNT],
}

impl ComponentTranslatability {
    /// Returns the [`PlatformFidelity`] cell for `platform`.
    #[must_use]
    pub const fn cell(&self, platform: PlatformFamily) -> &PlatformFidelity {
        &self.cells[platform.index()]
    }

    /// Returns `true` iff this component is [`FidelityGrade::Native`] on every platform family.
    #[must_use]
    pub fn is_universally_native(&self) -> bool {
        self.cells.iter().all(|c| c.grade.is_native())
    }

    /// Returns the lowest fidelity grade across all 7 platform families.
    ///
    /// Because [`FidelityGrade`] orders from highest fidelity (`Native`) to lowest
    /// (`LinkBridge`), the maximum ordered variant is the most degraded grade.
    #[must_use]
    pub fn worst_grade(&self) -> FidelityGrade {
        self.cells
            .iter()
            .map(|c| c.grade)
            .max()
            .unwrap_or(FidelityGrade::Native)
    }

    /// Returns every [`PlatformFamily`] where this component is [`FidelityGrade::Native`],
    /// in [`PlatformFamily::ALL`] order.
    #[must_use]
    pub fn native_platforms(&self) -> Vec<PlatformFamily> {
        self.cells
            .iter()
            .filter(|c| c.grade.is_native())
            .map(|c| c.platform)
            .collect()
    }
}

/// Per-platform count breakdown across all four [`FidelityGrade`] values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GradeSummary {
    /// Count of [`FidelityGrade::Native`] cells.
    pub native: usize,
    /// Count of [`FidelityGrade::StructuredDegradation`] cells.
    pub structured_degradation: usize,
    /// Count of [`FidelityGrade::TextFallback`] cells.
    pub text_fallback: usize,
    /// Count of [`FidelityGrade::LinkBridge`] cells.
    pub link_bridge: usize,
}

impl GradeSummary {
    /// Total cells counted across all four grades.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.native + self.structured_degradation + self.text_fallback + self.link_bridge
    }

    /// Total non-`Native` cells (`structured_degradation + text_fallback + link_bridge`).
    #[must_use]
    pub const fn degraded(&self) -> usize {
        self.structured_degradation + self.text_fallback + self.link_bridge
    }

    /// Returns `true` iff at least one cell is counted and zero cells are degraded.
    #[must_use]
    pub const fn is_fully_native(&self) -> bool {
        self.native > 0 && self.degraded() == 0
    }
}

/// Structural integrity violation detected by [`validate_catalogue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogueAuditError {
    /// A portable kind in [`REGISTRY`] has no row in [`CATALOGUE`].
    MissingPortableKind {
        /// Portable element kind missing from [`CATALOGUE`].
        kind: &'static str,
    },
    /// A row in [`CATALOGUE`] is unknown or non-portable in [`REGISTRY`].
    UnknownOrNonPortableKind {
        /// Element kind that is not a portable [`REGISTRY`] entry.
        kind: &'static str,
    },
    /// A kind appears more than once in [`CATALOGUE`].
    DuplicateCatalogueKind {
        /// Duplicate element kind name.
        kind: &'static str,
    },
    /// A kind appears more than once in [`REGISTRY`].
    DuplicateRegistryKind {
        /// Duplicate registry element kind name.
        kind: &'static str,
    },
    /// An expected non-portable directive (`conditional`/`raw`) is missing from [`REGISTRY`].
    MissingNonPortableDirective {
        /// Directive kind missing from [`REGISTRY`].
        kind: &'static str,
    },
    /// A row is missing a cell for `platform` (or column order does not match [`PlatformFamily::ALL`]).
    MissingOrMisorderedPlatformCell {
        /// Element kind whose row has a platform mismatch.
        kind: &'static str,
        /// Expected platform family at that column index.
        platform: PlatformFamily,
    },
    /// A non-`Native` cell lacks a non-empty named degradation contract.
    MissingDegradationContract {
        /// Element kind of the offending cell.
        kind: &'static str,
        /// Platform family of the offending cell.
        platform: PlatformFamily,
        /// Non-native grade requiring a contract.
        grade: FidelityGrade,
    },
    /// A `Native` cell unexpectedly carries a degradation contract string.
    UnexpectedDegradationContract {
        /// Element kind of the offending cell.
        kind: &'static str,
        /// Platform family of the offending cell.
        platform: PlatformFamily,
    },
}

impl fmt::Display for CatalogueAuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPortableKind { kind } => {
                write!(f, "portable registry kind {kind:?} missing from CATALOGUE")
            }
            Self::UnknownOrNonPortableKind { kind } => {
                write!(
                    f,
                    "CATALOGUE kind {kind:?} is unknown or non-portable in REGISTRY"
                )
            }
            Self::DuplicateCatalogueKind { kind } => {
                write!(f, "duplicate CATALOGUE row for kind {kind:?}")
            }
            Self::DuplicateRegistryKind { kind } => {
                write!(f, "duplicate REGISTRY entry for kind {kind:?}")
            }
            Self::MissingNonPortableDirective { kind } => {
                write!(
                    f,
                    "non-portable directive {kind:?} missing from vocabulary::REGISTRY"
                )
            }
            Self::MissingOrMisorderedPlatformCell { kind, platform } => {
                write!(
                    f,
                    "CATALOGUE row {kind:?} missing or misordered cell for platform {platform}"
                )
            }
            Self::MissingDegradationContract {
                kind,
                platform,
                grade,
            } => {
                write!(
                    f,
                    "CATALOGUE cell ({kind:?}, {platform}) has grade {grade} without a non-empty degradation contract"
                )
            }
            Self::UnexpectedDegradationContract { kind, platform } => {
                write!(
                    f,
                    "CATALOGUE cell ({kind:?}, {platform}) is native but carries a degradation contract"
                )
            }
        }
    }
}

impl std::error::Error for CatalogueAuditError {}

const fn native(platform: PlatformFamily) -> PlatformFidelity {
    PlatformFidelity {
        platform,
        grade: FidelityGrade::Native,
        degradation_contract: None,
    }
}

const fn structured(platform: PlatformFamily, contract: &'static str) -> PlatformFidelity {
    PlatformFidelity {
        platform,
        grade: FidelityGrade::StructuredDegradation,
        degradation_contract: Some(contract),
    }
}

const fn text_fb(platform: PlatformFamily, contract: &'static str) -> PlatformFidelity {
    PlatformFidelity {
        platform,
        grade: FidelityGrade::TextFallback,
        degradation_contract: Some(contract),
    }
}

const fn link_bridge(platform: PlatformFamily, contract: &'static str) -> PlatformFidelity {
    PlatformFidelity {
        platform,
        grade: FidelityGrade::LinkBridge,
        degradation_contract: Some(contract),
    }
}

/// Complete `39 × 7 = 273`-cell component translatability catalogue covering
/// every portable element kind in [`REGISTRY`] across all 7 [`PlatformFamily`]
/// targets.
pub const CATALOGUE: &[ComponentTranslatability] = &[
    ComponentTranslatability {
        kind: "document",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "alternate-screen frame with ANSI title header and horizontal rule",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain title line with ASCII underline rule",
            ),
            structured(
                PlatformFamily::Gemini,
                "single Gemtext document opened with # <title> heading",
            ),
            structured(
                PlatformFamily::Gopher,
                "RFC 1436 menu stream with leading i title line and .\\r\\n terminator",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "page",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "screen region with ANSI == <title> == header and sequential child flow",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain == <title> == banner followed by linear child lines",
            ),
            structured(
                PlatformFamily::Gemini,
                "top-level # or ## page heading with linear Gemtext body",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== <title> === banner followed by menu items",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "section",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "titled indented section with ANSI == <title> == header marker",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "== <title> == plain heading with indented body",
            ),
            structured(
                PlatformFamily::Gemini,
                "## <title> heading with sequential paragraphs",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== <title> === info banner with sequential menu lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "nav",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled Nav: <title> region with numbered [1]..[N] link targets",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "Nav: <title> plain-text navigation list with [N] label (target)",
            ),
            structured(
                PlatformFamily::Gemini,
                "## <title> heading grouping => Gemtext navigation links",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== <title> === banner grouping 1/0/h directory entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "heading",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            text_fb(
                PlatformFamily::PlainStdio,
                "Markdown-style # ASCII heading prefix",
            ),
            structured(
                PlatformFamily::Gemini,
                "Gemtext #/##/### heading with levels 4-6 clamped to ###",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "i=== <text> === info line with heading level flattened",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "card",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "Unicode box-drawn header frame with indented card content",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "+- <title> -+ ASCII framed block with indented body",
            ),
            structured(
                PlatformFamily::Gemini,
                "## <title> heading grouping card body",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== <title> === banner grouping card info lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "list",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            native(PlatformFamily::PlainStdio),
            structured(
                PlatformFamily::Gemini,
                "Gemtext * bullet lines with ordered/description structure in text",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "flattened i* info lines or 1 actionable directory items",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "item",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            native(PlatformFamily::PlainStdio),
            native(PlatformFamily::Gemini),
            text_fb(
                PlatformFamily::Gopher,
                "i* <text> info line preserving interactive child entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "table",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "pipe-delimited aligned terminal rows under Table: <title> header",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "pipe-delimited ASCII rows | col1 | col2 | under Table: <title>",
            ),
            structured(
                PlatformFamily::Gemini,
                "### <title> heading with pipe-delimited linear row blocks",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "i=== Table: <title> === header with pipe-delimited i row lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "row",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "pipe-delimited terminal table row | c1 | c2 |",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "pipe-delimited plain-text row | c1 | c2 |",
            ),
            structured(
                PlatformFamily::Gemini,
                "pipe-delimited Gemtext row line preserving column order",
            ),
            text_fb(PlatformFamily::Gopher, "i| c1 | c2 | Gopher info row line"),
        ],
    },
    ComponentTranslatability {
        kind: "cell",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "inline cell text joined by | delimiters inside row",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain cell text separated by | delimiters",
            ),
            text_fb(
                PlatformFamily::Gemini,
                "inline plain cell text inside row line",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "inline plain cell text inside i row line",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "image",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            text_fb(
                PlatformFamily::TerminalTui,
                "[Image: <alt>] (<src>) placeholder when inline terminal graphics are unavailable",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "[Image: <alt>] (<src>) plain-text alt fallback",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> <src> [Image] <alt> Gemtext link since Gemini has no inline images",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "I<alt>\\t<src> or g binary Gopher image item selector",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "link",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "ANSI-highlighted numbered link [N] label (target) selectable by index",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "numbered plain link [N] label (target) without ESC bytes",
            ),
            native(PlatformFamily::Gemini),
            native(PlatformFamily::Gopher),
        ],
    },
    ComponentTranslatability {
        kind: "master-detail",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled box-drawn Master-Detail container stacking list and detail regions",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "linear [Master-Detail: <title>] followed by list and detail sections",
            ),
            structured(
                PlatformFamily::Gemini,
                "sequential ## [Master-Detail] <title> list and detail sections preserving => navigation",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Master-Detail] <title> === menu with master entries and detail info block",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "detail",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled Detail indented pane region",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "[Detail] plain-text linear section",
            ),
            structured(
                PlatformFamily::Gemini,
                "### [Detail] <title> subsection in Gemtext",
            ),
            structured(
                PlatformFamily::Gopher,
                "i[Detail] info block in Gopher menu",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "text",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            native(PlatformFamily::PlainStdio),
            native(PlatformFamily::Gemini),
            native(PlatformFamily::Gopher),
        ],
    },
    ComponentTranslatability {
        kind: "strong",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            text_fb(
                PlatformFamily::PlainStdio,
                "**<text>** plain ASCII emphasis boundary with zero ESC bytes",
            ),
            text_fb(
                PlatformFamily::Gemini,
                "flattened plain text since Gemtext has no inline emphasis",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "flattened plain i info text since Gopher has no inline styling",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "emphasis",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            text_fb(
                PlatformFamily::PlainStdio,
                "_<text>_ plain ASCII emphasis boundary with zero ESC bytes",
            ),
            text_fb(
                PlatformFamily::Gemini,
                "flattened plain text since Gemtext has no inline emphasis",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "flattened plain i info text since Gopher has no inline styling",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "form",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "sequential labelled terminal field prompts paired with submit action",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "line-oriented Form: <label> prompt list with submit command",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "### Form: <label> with per-field => /input/<name> Gemini 10/11 prompt links",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "RFC 1436 type-7 search/input selector followed by lowered child fields",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "field",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "inline labelled input prompt Label: [value] with password/secret masking",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain Label: [value] line prompt with masked secrets and zero ESC bytes",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> <route> Input: <label> mapped to Gemini 10/11 single-prompt query",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "RFC 1436 type-7 <label>\\t<base>/input/<name> field input selector",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "alert",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "ANSI-highlighted [ALERT:<kind>] status banner",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain [ALERT:<kind>] <message> status line",
            ),
            structured(
                PlatformFamily::Gemini,
                "> [ALERT:<kind>] <message> Gemtext quote callout",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "i[ALERT:<kind>] <message> info banner line",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "button",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "bracketed < label > trigger mapped to keyboard action",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain < label > trigger paired with numbered action command",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> <base>/action/<action> <label> Gemtext action link",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "1<label>\\t<base>/action/<action> Gopher directory action entry",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "dialog",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "framed ANSI Dialog overlay block preserving confirmation actions",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "inline [Dialog: <title>] confirmation block with explicit action prompts",
            ),
            structured(
                PlatformFamily::Gemini,
                "dedicated ## [Dialog] <title> section with => confirm/cancel links",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Dialog] <title> === confirmation block with explicit 1 action entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "menu",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "titled Menu: <title> command list with selectable entries",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "flat [Menu: <title>] plain-text command list",
            ),
            structured(
                PlatformFamily::Gemini,
                "## [Menu] <title> section grouping => command links",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Menu] <title> === banner followed by 1 command entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "menu-item",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "selectable bulleted command entry inside terminal menu list",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain * <label> menu command entry",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> <base>/action/<action> <label> Gemtext command link",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "1<label>\\t<base>/action/<action> Gopher menu command line",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "toolbar",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled inverse-video Toolbar strip with child actions",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain [Toolbar: <title>] sequential action list",
            ),
            structured(
                PlatformFamily::Gemini,
                "## [Toolbar] <title> section grouping => action links",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Toolbar] <title> === banner grouping 1 action entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "sidebar",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled box-drawn secondary Sidebar region",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "linearized [Sidebar: <title>] secondary section without spatial docking",
            ),
            structured(
                PlatformFamily::Gemini,
                "sequential ## [Sidebar] <title> Gemtext section",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Sidebar] <title> === sequential info section",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "tabs",
        cells: [
            structured(
                PlatformFamily::WebHtml,
                "zero-JS ARIA tablist with server-routed tab switching and hidden inactive tabpanels",
            ),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "titled Tabs: <title> strip with active/inactive tab markers",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "linear [Tabs: <title>] header summary with sequential tab content",
            ),
            structured(
                PlatformFamily::Gemini,
                "## [Tabs] <title> with => tab selector links and tab panel body",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Tabs] <title> === with 1 tab selectors and i panel lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "tab",
        cells: [
            structured(
                PlatformFamily::WebHtml,
                "zero-JS ARIA tab button paired with role=tabpanel section routed via server state",
            ),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "[* <label>] / [  <label>] highlighted tab header and indented panel content",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "[* <label>] / [  <label>] plain section header and content",
            ),
            structured(
                PlatformFamily::Gemini,
                "### [Tab] <label> subsection or => tab action link with panel body",
            ),
            structured(
                PlatformFamily::Gopher,
                "1[Tab] <label> action selector or i[Tab] heading with panel lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "settings",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "framed box-drawn Settings configuration section",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain +- Settings: <title> -+ linear configuration list",
            ),
            structured(
                PlatformFamily::Gemini,
                "## [Settings] <title> section grouping preference prompt links",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== [Settings] <title> === menu grouping preference selectors",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "preference",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled preference control ([x]/[ ] toggle or Label (kind): [value])",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "plain [x]/[ ] or Label (kind): [value] setting line with zero ESC bytes",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> <base>/input/<bind> Preference: <label> Gemini 10 prompt link",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "7<label> (<kind>: <value>)\\t<base>/input/<bind> Gopher type-7 preference setter",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "note",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "dimmed ANSI Note: annotation block",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "Note: <text> plain annotation line",
            ),
            structured(
                PlatformFamily::Gemini,
                "> <text> Gemtext blockquote annotation",
            ),
            text_fb(PlatformFamily::Gopher, "iNote: <text> info annotation line"),
        ],
    },
    ComponentTranslatability {
        kind: "code",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            native(PlatformFamily::PlainStdio),
            text_fb(
                PlatformFamily::Gemini,
                "inline backtick-delimited text since Gemtext lacks inline code spans",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "verbatim i info text without inline code styling",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "pre",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            native(PlatformFamily::PlainStdio),
            native(PlatformFamily::Gemini),
            structured(
                PlatformFamily::Gopher,
                "verbatim per-line i preformatted rows sanitized against bare terminator lines",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "divider",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            native(PlatformFamily::TerminalTui),
            text_fb(
                PlatformFamily::PlainStdio,
                "--- ASCII horizontal separator line",
            ),
            text_fb(
                PlatformFamily::Gemini,
                "--- plain separator line since Gemtext has no rule syntax",
            ),
            text_fb(PlatformFamily::Gopher, "i--- Gopher info separator line"),
        ],
    },
    ComponentTranslatability {
        kind: "panel",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "Unicode box-drawn header frame for panel container",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "+- <title> -+ ASCII panel frame with indented body",
            ),
            structured(
                PlatformFamily::Gemini,
                "## <title> heading grouping panel content",
            ),
            structured(
                PlatformFamily::Gopher,
                "i=== <title> === banner grouping panel items",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "split",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "labelled [Split: <dir>] layout collapsing cleanly to stacked regions when narrow",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "linearized [Split: <dir>] sequential child panes without spatial splitting",
            ),
            structured(
                PlatformFamily::Gemini,
                "sequential Gemtext child sections preserving all pane content and actions",
            ),
            structured(
                PlatformFamily::Gopher,
                "sequential Gopher menu blocks preserving all pane entries",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "status-bar",
        cells: [
            native(PlatformFamily::WebHtml),
            native(PlatformFamily::Wasm),
            native(PlatformFamily::NativeGui),
            structured(
                PlatformFamily::TerminalTui,
                "inverse-video terminal Status: <text> strip",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "trailing [Status] <text> plain-text line",
            ),
            structured(
                PlatformFamily::Gemini,
                "trailing > Status: <text> Gemtext quote line",
            ),
            text_fb(
                PlatformFamily::Gopher,
                "trailing iStatus: <text> Gopher info line",
            ),
        ],
    },
    ComponentTranslatability {
        kind: "embed-slot",
        cells: [
            structured(
                PlatformFamily::WebHtml,
                "<roc-wasm-app> paired with mandatory <noscript> semantic fallback, or SSR <section> when WASM disabled",
            ),
            native(PlatformFamily::Wasm),
            structured(
                PlatformFamily::NativeGui,
                "isolated sub-surface host container with explicit semantic fallback summary",
            ),
            structured(
                PlatformFamily::TerminalTui,
                "multiplexed child WorldHub pane or [Embed: <app>] <fallback> preserving Embed isolation",
            ),
            text_fb(
                PlatformFamily::PlainStdio,
                "[Embed: <app>] <fallback> plain summary with standalone launch command",
            ),
            link_bridge(
                PlatformFamily::Gemini,
                "=> /apps/<app> <fallback> standalone Gemtext link preserving Embed isolation",
            ),
            link_bridge(
                PlatformFamily::Gopher,
                "1<fallback>\\t/apps/<app> standalone Gopher directory link preserving Embed isolation",
            ),
        ],
    },
];

/// Looks up the full 7-platform [`ComponentTranslatability`] row for `kind`.
#[must_use]
pub fn lookup(kind: &str) -> Option<&'static ComponentTranslatability> {
    CATALOGUE.iter().find(|row| row.kind == kind)
}

/// Looks up the single [`PlatformFidelity`] cell for `(kind, platform)`.
#[must_use]
pub fn cell(kind: &str, platform: PlatformFamily) -> Option<&'static PlatformFidelity> {
    lookup(kind).map(|row| row.cell(platform))
}

/// Returns the [`FidelityGrade`] for `(kind, platform)`, if `kind` is portable.
#[must_use]
pub fn grade(kind: &str, platform: PlatformFamily) -> Option<FidelityGrade> {
    cell(kind, platform).map(|c| c.grade)
}

/// Returns the named degradation contract for `(kind, platform)`, or `None`
/// when `kind` is unknown or its grade on `platform` is [`FidelityGrade::Native`].
#[must_use]
pub fn degradation_contract(kind: &str, platform: PlatformFamily) -> Option<&'static str> {
    cell(kind, platform).and_then(|c| c.degradation_contract)
}

/// Returns all portable element kinds that have `target_grade` on `platform`,
/// in [`CATALOGUE`] order.
#[must_use]
pub fn kinds_with_grade(
    platform: PlatformFamily,
    target_grade: FidelityGrade,
) -> Vec<&'static str> {
    CATALOGUE
        .iter()
        .filter(|row| row.cell(platform).grade == target_grade)
        .map(|row| row.kind)
        .collect()
}

/// Returns every non-`Native` `(kind, cell)` pair on `platform`, in
/// [`CATALOGUE`] order.
#[must_use]
pub fn degraded_cells(platform: PlatformFamily) -> Vec<(&'static str, &'static PlatformFidelity)> {
    CATALOGUE
        .iter()
        .filter_map(|row| {
            let c = row.cell(platform);
            if c.grade.is_native() {
                None
            } else {
                Some((row.kind, c))
            }
        })
        .collect()
}

/// Computes the [`GradeSummary`] counts across all rows in [`CATALOGUE`] for
/// `platform`.
#[must_use]
pub fn summary_for_platform(platform: PlatformFamily) -> GradeSummary {
    let mut summary = GradeSummary::default();
    for row in CATALOGUE {
        match row.cell(platform).grade {
            FidelityGrade::Native => summary.native += 1,
            FidelityGrade::StructuredDegradation => summary.structured_degradation += 1,
            FidelityGrade::TextFallback => summary.text_fallback += 1,
            FidelityGrade::LinkBridge => summary.link_bridge += 1,
        }
    }
    summary
}

/// Returns all portable element kinds that are [`FidelityGrade::Native`] on
/// every platform family, in [`CATALOGUE`] order.
#[must_use]
pub fn universally_native_kinds() -> Vec<&'static str> {
    CATALOGUE
        .iter()
        .filter(|row| row.is_universally_native())
        .map(|row| row.kind)
        .collect()
}

/// Compares two platform families and returns every portable element kind whose
/// [`FidelityGrade`] differs between `a` and `b`, in [`CATALOGUE`] order.
#[must_use]
pub fn compare_platforms(
    a: PlatformFamily,
    b: PlatformFamily,
) -> Vec<(&'static str, FidelityGrade, FidelityGrade)> {
    CATALOGUE
        .iter()
        .filter_map(|row| {
            let ga = row.cell(a).grade;
            let gb = row.cell(b).grade;
            (ga != gb).then_some((row.kind, ga, gb))
        })
        .collect()
}

/// Returns every [`PlatformFamily`] where `kind` has `target_grade`, in
/// [`PlatformFamily::ALL`] order (empty if `kind` is unknown).
#[must_use]
pub fn platforms_with_grade(kind: &str, target_grade: FidelityGrade) -> Vec<PlatformFamily> {
    lookup(kind).map_or_else(Vec::new, |row| {
        row.cells
            .iter()
            .filter(|c| c.grade == target_grade)
            .map(|c| c.platform)
            .collect()
    })
}

/// Audits [`CATALOGUE`] against [`REGISTRY`] and [`NON_PORTABLE_KINDS`],
/// verifying exact 39-element portable bijection, complete 7-platform cell
/// ordering, and strict `degradation_contract` invariants.
///
/// # Errors
///
/// Returns every [`CatalogueAuditError`] found across the registry and
/// catalogue tables.
pub fn validate_catalogue() -> Result<(), Vec<CatalogueAuditError>> {
    let mut errors = Vec::new();

    let mut registry_all = BTreeSet::new();
    for spec in REGISTRY {
        if !registry_all.insert(spec.name) {
            errors.push(CatalogueAuditError::DuplicateRegistryKind { kind: spec.name });
        }
    }

    for &directive in NON_PORTABLE_KINDS {
        if !registry_all.contains(directive) {
            errors.push(CatalogueAuditError::MissingNonPortableDirective { kind: directive });
        }
    }

    let mut catalogue_seen = BTreeSet::new();
    for row in CATALOGUE {
        if !catalogue_seen.insert(row.kind) {
            errors.push(CatalogueAuditError::DuplicateCatalogueKind { kind: row.kind });
        }
        if !vocabulary::is_portable_kind(row.kind) {
            errors.push(CatalogueAuditError::UnknownOrNonPortableKind { kind: row.kind });
        }

        for (idx, expected_platform) in PlatformFamily::ALL.iter().copied().enumerate() {
            let cell = &row.cells[idx];
            if cell.platform != expected_platform {
                errors.push(CatalogueAuditError::MissingOrMisorderedPlatformCell {
                    kind: row.kind,
                    platform: expected_platform,
                });
            }
            if cell.grade.requires_degradation_contract() {
                let has_contract = cell
                    .degradation_contract
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_contract {
                    errors.push(CatalogueAuditError::MissingDegradationContract {
                        kind: row.kind,
                        platform: cell.platform,
                        grade: cell.grade,
                    });
                }
            } else if cell.degradation_contract.is_some() {
                errors.push(CatalogueAuditError::UnexpectedDegradationContract {
                    kind: row.kind,
                    platform: cell.platform,
                });
            }
        }
    }

    for spec in REGISTRY {
        if vocabulary::is_portable_kind(spec.name) && !catalogue_seen.contains(spec.name) {
            errors.push(CatalogueAuditError::MissingPortableKind { kind: spec.name });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_passes_structural_audit_and_has_273_cells() {
        assert_eq!(validate_catalogue(), Ok(()));
        assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
        let total: usize = PlatformFamily::ALL
            .iter()
            .map(|&p| summary_for_platform(p).total())
            .sum();
        assert_eq!(total, TOTAL_CELL_COUNT);
        assert_eq!(total, 273);
    }

    #[test]
    fn platform_family_roundtrips_and_indexes_match_all() {
        for (i, &platform) in PlatformFamily::ALL.iter().enumerate() {
            assert_eq!(platform.index(), i);
            assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
            assert_eq!(platform.to_string(), platform.as_str());
        }
        assert_eq!(PlatformFamily::parse("unknown"), None);
    }

    #[test]
    fn parity_summary_and_platform_comparison_helpers() {
        let wasm = summary_for_platform(PlatformFamily::Wasm);
        assert_eq!(wasm.degraded(), 0);
        assert!(wasm.is_fully_native());
        assert_eq!(wasm.total(), PORTABLE_KIND_COUNT);

        let web = summary_for_platform(PlatformFamily::WebHtml);
        assert_eq!(web.native + web.degraded(), PORTABLE_KIND_COUNT);
        assert!(!web.is_fully_native());

        let universal = universally_native_kinds();
        assert!(universal.contains(&"text"));
        assert!(!universal.contains(&"image"));

        let text_row = lookup("text").unwrap();
        assert!(text_row.is_universally_native());
        assert_eq!(text_row.worst_grade(), FidelityGrade::Native);
        assert_eq!(text_row.native_platforms().len(), PlatformFamily::COUNT);

        let image_row = lookup("image").unwrap();
        assert!(!image_row.is_universally_native());
        assert_eq!(image_row.worst_grade(), FidelityGrade::LinkBridge);
        assert_eq!(
            platforms_with_grade("image", FidelityGrade::LinkBridge),
            vec![PlatformFamily::Gemini, PlatformFamily::Gopher]
        );
        assert!(platforms_with_grade("nonexistent", FidelityGrade::Native).is_empty());

        assert!(compare_platforms(PlatformFamily::Wasm, PlatformFamily::Wasm).is_empty());
        let web_vs_wasm = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Wasm);
        let diff_kinds: Vec<&str> = web_vs_wasm.iter().map(|(k, _, _)| *k).collect();
        assert_eq!(diff_kinds, vec!["tabs", "tab", "embed-slot"]);
    }
}
