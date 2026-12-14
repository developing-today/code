//! panic = "abort" vs catch_unwind conflict lint (#25578).
//!
//! Oracle: the issue's acceptance criteria — a workspace or
//! crate that configures `panic = "abort"` in
//! `[profile.release]` while calling `std::panic::catch_unwind`
//! in non-test code has a silent conflict: under the abort
//! strategy there is no unwinding to catch, so `catch_unwind`
//! is dead/ineffective and a recoverable panic aborts the
//! whole process instead of being handled. Test code is
//! exempt: test harnesses run under their own profile and a
//! `catch_unwind` in tests does not ship in the release path.
//!
//! The lint is pure: it consumes snapshots of profile
//! configuration and source files and emits findings. It
//! performs no I/O.

/// One `[profile.*]` configuration snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSnapshot {
    /// Profile name, e.g. `"release"`, `"dev"`.
    pub profile: String,
    /// The profile's `panic` value when set
    /// (`"abort"` / `"unwind"`).
    pub panic: Option<String>,
}

/// One source file snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSnapshot {
    pub path: String,
    /// True for test code (`#[cfg(test)]` modules and
    /// integration tests), which this lint exempts.
    pub test_code: bool,
    /// Number of `catch_unwind` call sites in the file.
    pub catch_unwind_calls: usize,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanicRule {
    /// `panic = "abort"` in `[profile.release]` while
    /// non-test code calls `catch_unwind`.
    CatchUnwindUnderAbort,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanicFinding {
    pub rule: PanicRule,
    pub subject: String,
    pub detail: String,
}

/// Whether the release profile aborts on panic.
pub fn release_aborts(profiles: &[ProfileSnapshot]) -> bool {
    profiles.iter().any(|p| {
        p.profile == "release"
            && matches!(&p.panic, Some(v) if v.trim() == "abort")
    })
}

/// Whether `catch_unwind` can actually catch under a panic
/// strategy value: it is effective only when the strategy is
/// not `"abort"`.
pub fn catch_unwind_effective(panic: Option<&str>) -> bool {
    !matches!(panic, Some(v) if v.trim() == "abort")
}

/// Run the lint over profile and source snapshots. Findings
/// follow source input order, so output is stable for
/// scheduled diffs.
pub fn lint(profiles: &[ProfileSnapshot], sources: &[SourceSnapshot]) -> Vec<PanicFinding> {
    let mut findings = Vec::new();
    if !release_aborts(profiles) {
        return findings;
    }
    for s in sources {
        if s.test_code || s.catch_unwind_calls == 0 {
            continue;
        }
        findings.push(PanicFinding {
            rule: PanicRule::CatchUnwindUnderAbort,
            subject: s.path.clone(),
            detail: format!(
                "{} calls catch_unwind {} time(s) in non-test code, but \
                 [profile.release] sets panic = \"abort\": catch_unwind \
                 cannot catch under the abort strategy, so recoverable \
                 panics abort the process",
                s.path, s.catch_unwind_calls
            ),
        });
    }
    findings
}
