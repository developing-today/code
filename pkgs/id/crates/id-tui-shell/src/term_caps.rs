//! Terminal capability negotiation descriptor and hooks for `id-tui-shell`.
//!
//! Negotiates optional terminal enhancements without ever breaking plain
//! ASCII / keyboard-only terminals:
//!
//! * [`GraphicsGate`] — Kitty graphics protocol, Sixel, or none (ASCII/Unicode fallback).
//! * [`MouseMode`] — SGR 1006 mouse tracking with guaranteed arrow-key fallback.
//! * [`AudioHook`] — optional audio output gated by `audio.tone` / `audio.beep`
//!   capabilities or explicit bell opt-in.

/// Graphics protocol gate negotiated for the active terminal session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphicsGate {
    /// No inline raster graphics; use Unicode/ASCII fallback.
    None,
    /// Sixel raster graphics supported.
    Sixel,
    /// Kitty graphics protocol supported.
    Kitty,
}

impl GraphicsGate {
    /// Stable protocol identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sixel => "sixel",
            Self::Kitty => "kitty",
        }
    }

    /// Returns `true` if raster images/frames can be transmitted inline.
    #[must_use]
    pub const fn supports_images(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Select the highest-fidelity graphics gate from terminal probe flags.
    #[must_use]
    pub const fn negotiate(kitty_supported: bool, sixel_supported: bool) -> Self {
        if kitty_supported {
            Self::Kitty
        } else if sixel_supported {
            Self::Sixel
        } else {
            Self::None
        }
    }
}

/// Pointer/mouse tracking mode with explicit keyboard fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseMode {
    /// Mouse disabled; navigation uses arrow keys and `Tab`/`BackTab`.
    Disabled,
    /// SGR 1006 mouse reporting enabled (arrow-key navigation remains active).
    Sgr1006,
}

impl MouseMode {
    /// ANSI escape sequence to enable this mode, if any.
    #[must_use]
    pub const fn enable_seq(self) -> Option<&'static str> {
        match self {
            Self::Disabled => None,
            Self::Sgr1006 => Some("\x1b[?1000h\x1b[?1006h"),
        }
    }

    /// ANSI escape sequence to disable this mode, if any.
    #[must_use]
    pub const fn disable_seq(self) -> Option<&'static str> {
        match self {
            Self::Disabled => None,
            Self::Sgr1006 => Some("\x1b[?1006l\x1b[?1000l"),
        }
    }

    /// Arrow-key fallback is always available in both modes.
    #[must_use]
    pub const fn has_arrow_key_fallback(self) -> bool {
        true
    }
}

/// Optional terminal audio hook gated by configuration or capability grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioHook {
    /// Audio output suppressed (default safe posture).
    Disabled,
    /// Terminal BEL (`\x07`) fallback when explicitly opted in.
    Bell,
    /// Capability-backed audio output (`audio.tone` or `audio.beep`).
    CapGranted(&'static str),
}

impl AudioHook {
    /// Allowed capability names recognized by the terminal audio hook.
    pub const AUDIO_CAPS: &'static [&'static str] = &["audio.tone", "audio.beep"];

    /// Returns `true` when any audio cue can be emitted.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    /// Returns the terminal BEL byte sequence (`b"\x07"`) when audio is
    /// enabled, or an empty slice when suppressed.
    #[must_use]
    pub const fn bell_bytes(self) -> &'static [u8] {
        if self.is_enabled() { b"\x07" } else { b"" }
    }

    /// Negotiate audio hook from granted capability names and bell preference.
    #[must_use]
    pub fn negotiate(granted_caps: &[&str], allow_bell: bool) -> Self {
        if granted_caps.contains(&"audio.tone") {
            Self::CapGranted("audio.tone")
        } else if granted_caps.contains(&"audio.beep") {
            Self::CapGranted("audio.beep")
        } else if allow_bell {
            Self::Bell
        } else {
            Self::Disabled
        }
    }
}

/// Probe inputs used to negotiate [`TerminalCapabilities`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalProbe {
    /// `TERM` supports ANSI escape sequences.
    pub ansi: bool,
    /// Terminal advertises UTF-8 / Unicode rendering.
    pub unicode: bool,
    /// Terminal supports Kitty graphics protocol.
    pub kitty_graphics: bool,
    /// Terminal supports Sixel graphics.
    pub sixel_graphics: bool,
    /// Caller/user permits SGR 1006 mouse tracking.
    pub allow_mouse: bool,
    /// Caller/user permits terminal bell fallback.
    pub allow_bell: bool,
}

impl TerminalProbe {
    /// Construct a [`TerminalProbe`] from explicit environment variable values
    /// (`TERM`, `COLORTERM`, `LANG`, `LC_ALL`, `KITTY_WINDOW_ID`) and CLI flags.
    #[must_use]
    pub fn from_env_vars(
        term: Option<&str>,
        colorterm: Option<&str>,
        lang: Option<&str>,
        lc_all: Option<&str>,
        kitty_window_id: Option<&str>,
        allow_mouse: bool,
        allow_bell: bool,
    ) -> Self {
        let term_lower = term.unwrap_or("").trim().to_ascii_lowercase();
        let colorterm_non_empty = colorterm.is_some_and(|v| !v.trim().is_empty());
        let ansi =
            (!term_lower.is_empty() && term_lower != "dumb") || colorterm_non_empty;

        let locale = lc_all
            .filter(|v| !v.trim().is_empty())
            .or_else(|| lang.filter(|v| !v.trim().is_empty()));
        let unicode = locale.map_or_else(
            || ansi && !matches!(term_lower.as_str(), "vt100" | "ascii" | "dumb"),
            |loc| {
                let lower = loc.to_ascii_lowercase();
                lower.contains("utf-8") || lower.contains("utf8")
            },
        );

        let kitty_graphics = kitty_window_id.is_some_and(|v| !v.trim().is_empty())
            || term_lower.contains("kitty");
        let sixel_graphics = term_lower.contains("sixel")
            || term_lower.contains("mlterm")
            || term_lower.contains("foot")
            || term_lower.contains("wezterm");

        Self {
            ansi,
            unicode,
            kitty_graphics,
            sixel_graphics,
            allow_mouse,
            allow_bell,
        }
    }

    /// Probe the current process environment (`TERM`, `COLORTERM`, `LANG`,
    /// `LC_ALL`, `KITTY_WINDOW_ID`, `ID_AUDIO`) combined with CLI opt-in flags.
    #[must_use]
    pub fn from_env(allow_mouse: bool, allow_bell: bool) -> Self {
        let term = std::env::var("TERM").ok();
        let colorterm = std::env::var("COLORTERM").ok();
        let lang = std::env::var("LANG").ok();
        let lc_all = std::env::var("LC_ALL").ok();
        let kitty_window_id = std::env::var("KITTY_WINDOW_ID").ok();
        let env_bell = std::env::var("ID_AUDIO")
            .ok()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("bell"));
        Self::from_env_vars(
            term.as_deref(),
            colorterm.as_deref(),
            lang.as_deref(),
            lc_all.as_deref(),
            kitty_window_id.as_deref(),
            allow_mouse,
            allow_bell || env_bell,
        )
    }
}

/// Complete negotiated capability descriptor for a terminal session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCapabilities {
    /// ANSI color/SGR styling enabled.
    pub ansi: bool,
    /// Unicode box drawing and glyphs enabled (otherwise plain ASCII).
    pub unicode: bool,
    /// Inline graphics protocol gate.
    pub graphics: GraphicsGate,
    /// Mouse tracking mode (always preserves arrow-key fallback).
    pub mouse: MouseMode,
    /// Optional audio output hook.
    pub audio: AudioHook,
}

impl TerminalCapabilities {
    /// Safe baseline for unknown / non-TTY / escape-free stdio sessions.
    #[must_use]
    pub const fn default_safe() -> Self {
        Self {
            ansi: false,
            unicode: false,
            graphics: GraphicsGate::None,
            mouse: MouseMode::Disabled,
            audio: AudioHook::Disabled,
        }
    }

    /// Negotiate session capabilities from terminal probes and granted caps.
    #[must_use]
    pub fn negotiate(probe: TerminalProbe, granted_caps: &[&str]) -> Self {
        let graphics = if probe.ansi {
            GraphicsGate::negotiate(probe.kitty_graphics, probe.sixel_graphics)
        } else {
            GraphicsGate::None
        };
        let mouse = if probe.ansi && probe.allow_mouse {
            MouseMode::Sgr1006
        } else {
            MouseMode::Disabled
        };
        let audio = AudioHook::negotiate(granted_caps, probe.allow_bell);
        Self {
            ansi: probe.ansi,
            unicode: probe.unicode,
            graphics,
            mouse,
            audio,
        }
    }

    /// Human-readable one-line summary for diagnostics and Platforms docs.
    #[must_use]
    pub fn summary(self) -> String {
        format!(
            "ansi={} unicode={} graphics={} mouse={} arrow_fallback={} audio={}",
            self.ansi,
            self.unicode,
            self.graphics.as_str(),
            match self.mouse {
                MouseMode::Disabled => "off",
                MouseMode::Sgr1006 => "sgr1006",
            },
            self.mouse.has_arrow_key_fallback(),
            match self.audio {
                AudioHook::Disabled => "off",
                AudioHook::Bell => "bell",
                AudioHook::CapGranted(cap) => cap,
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_safe_disables_all_optional_enhancements() {
        let caps = TerminalCapabilities::default_safe();
        assert!(!caps.ansi);
        assert!(!caps.unicode);
        assert_eq!(caps.graphics, GraphicsGate::None);
        assert!(!caps.graphics.supports_images());
        assert_eq!(caps.mouse, MouseMode::Disabled);
        assert!(caps.mouse.has_arrow_key_fallback());
        assert_eq!(caps.audio, AudioHook::Disabled);
    }

    #[test]
    fn negotiate_prefers_kitty_over_sixel_and_requires_ansi() {
        let no_ansi = TerminalProbe {
            ansi: false,
            kitty_graphics: true,
            sixel_graphics: true,
            allow_mouse: true,
            ..TerminalProbe::default()
        };
        let caps = TerminalCapabilities::negotiate(no_ansi, &[]);
        assert_eq!(caps.graphics, GraphicsGate::None);
        assert_eq!(caps.mouse, MouseMode::Disabled);

        let kitty = TerminalProbe {
            ansi: true,
            unicode: true,
            kitty_graphics: true,
            sixel_graphics: true,
            allow_mouse: true,
            allow_bell: false,
        };
        let caps = TerminalCapabilities::negotiate(kitty, &["audio.tone"]);
        assert_eq!(caps.graphics, GraphicsGate::Kitty);
        assert!(caps.graphics.supports_images());
        assert_eq!(caps.mouse, MouseMode::Sgr1006);
        assert!(caps.mouse.enable_seq().is_some());
        assert!(caps.mouse.disable_seq().is_some());
        assert_eq!(caps.audio, AudioHook::CapGranted("audio.tone"));

        let sixel = TerminalProbe {
            ansi: true,
            sixel_graphics: true,
            ..TerminalProbe::default()
        };
        let caps = TerminalCapabilities::negotiate(sixel, &["audio.beep"]);
        assert_eq!(caps.graphics, GraphicsGate::Sixel);
        assert_eq!(caps.audio, AudioHook::CapGranted("audio.beep"));
    }

    #[test]
    fn audio_falls_back_to_bell_only_when_allowed() {
        assert_eq!(AudioHook::negotiate(&[], false), AudioHook::Disabled);
        assert_eq!(AudioHook::negotiate(&[], true), AudioHook::Bell);
        assert!(AudioHook::Bell.is_enabled());
        assert!(!AudioHook::Disabled.is_enabled());
        assert_eq!(AudioHook::Bell.bell_bytes(), b"\x07");
        assert_eq!(AudioHook::Disabled.bell_bytes(), b"");
    }

    #[test]
    fn probe_from_env_vars_negotiates_kitty_utf8_and_dumb_ascii_fallbacks() {
        let kitty_probe = TerminalProbe::from_env_vars(
            Some("xterm-256color"),
            Some("truecolor"),
            Some("en_US.UTF-8"),
            None,
            Some("42"),
            true,
            true,
        );
        let kitty_caps = TerminalCapabilities::negotiate(kitty_probe, &[]);
        assert!(kitty_caps.ansi);
        assert!(kitty_caps.unicode);
        assert_eq!(kitty_caps.graphics, GraphicsGate::Kitty);
        assert_eq!(kitty_caps.mouse, MouseMode::Sgr1006);
        assert_eq!(kitty_caps.audio, AudioHook::Bell);

        let dumb_probe = TerminalProbe::from_env_vars(
            Some("dumb"),
            None,
            Some("en_US.UTF-8"),
            Some("C"),
            Some("42"),
            true,
            false,
        );
        let dumb_caps = TerminalCapabilities::negotiate(dumb_probe, &[]);
        assert!(!dumb_caps.ansi);
        assert!(!dumb_caps.unicode);
        assert_eq!(dumb_caps.graphics, GraphicsGate::None);
        assert_eq!(dumb_caps.mouse, MouseMode::Disabled);
        assert_eq!(dumb_caps.audio, AudioHook::Disabled);
    }
}
