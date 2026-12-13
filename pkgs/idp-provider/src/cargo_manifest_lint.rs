//! Cargo workspace manifest lint (issue #24967).
//!
//! Oracles: the Cargo book — in a virtual workspace (a root
//! `[workspace]` manifest with no `[package]`), the resolver defaults
//! to `"1"` when unset, silently opting the whole workspace out of
//! the resolver-v2 feature unification the 2021+ editions expect, so
//! the root must set `resolver = "2"` (or `"3"`) explicitly. And in a
//! member manifest, `[profile.*]` and `[patch]` tables are *ignored*
//! — Cargo only honours them in the workspace root — so a member
//! carrying one is dead configuration that misleads every reader.
//!
//! The lint works on manifest text with a deliberately small TOML
//! subset reader (table headers + `key = "value"` lines) so it can
//! run in CI over every manifest without a TOML dependency, and be
//! tested in the crate's normal test path.

/// How a manifest participates in its workspace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestClass {
    /// `[workspace]` and no `[package]`: a virtual root.
    VirtualRoot,
    /// `[package]` and no `[workspace]`: a plain member.
    Member,
    /// Both: a root package that is also its workspace root. The
    /// resolver rule applies (it is a root); the ignored-table rule
    /// does not (its profile/patch tables take effect).
    RootPackage,
    /// Neither table: not a Cargo manifest we can classify.
    Unknown,
}

/// The lint rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestRule {
    /// Virtual root sets no `resolver` in `[workspace]`.
    MissingResolver,
    /// Virtual/root `[workspace]` sets a resolver other than
    /// `"2"` or `"3"`.
    UnsupportedResolver,
    /// Member defines a `[profile.*]` table Cargo ignores there.
    IgnoredProfileTable,
    /// Member defines a `[patch]` / `[patch.*]` table Cargo ignores
    /// there.
    IgnoredPatchTable,
}

/// One rule violation in one manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestFinding {
    pub rule: ManifestRule,
    pub detail: String,
}

/// Classify a manifest from the tables it declares.
pub fn classify(manifest: &str) -> ManifestClass {
    let mut has_workspace = false;
    let mut has_package = false;
    for header in table_headers(manifest) {
        match header.as_str() {
            "workspace" => has_workspace = true,
            "package" => has_package = true,
            _ => {}
        }
    }
    match (has_workspace, has_package) {
        (true, false) => ManifestClass::VirtualRoot,
        (false, true) => ManifestClass::Member,
        (true, true) => ManifestClass::RootPackage,
        (false, false) => ManifestClass::Unknown,
    }
}

/// Every table header in the manifest, dotted path as written
/// (`workspace`, `profile.release`, `patch.crates-io`, ...),
/// comments and surrounding whitespace stripped.
fn table_headers(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in manifest.lines() {
        let line = strip_comment(line).trim();
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            out.push(line[1..line.len() - 1].trim().to_string());
        }
    }
    out
}

/// Remove a trailing `#` comment that is not inside a quoted string.
fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

/// The string value of `key` set directly under table `table`
/// (not under any sub-table), if present.
fn table_string_value(manifest: &str, table: &str, key: &str) -> Option<String> {
    let mut current: Option<String> = None;
    for raw in manifest.lines() {
        let line = strip_comment(raw).trim();
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            current = Some(line[1..line.len() - 1].trim().to_string());
            continue;
        }
        if current.as_deref() == Some(table) {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    let v = v.trim();
                    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
                        return Some(v[1..v.len() - 1].to_string());
                    }
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

/// Lint one manifest. Virtual roots and root packages must declare
/// an explicit supported resolver; members must not carry ignored
/// `[profile.*]` / `[patch]` tables. `Unknown` manifests produce no
/// findings (the caller decides whether an unclassifiable manifest
/// is itself an error).
pub fn lint_manifest(manifest: &str) -> Vec<ManifestFinding> {
    let class = classify(manifest);
    let mut findings = Vec::new();
    match class {
        ManifestClass::VirtualRoot | ManifestClass::RootPackage => {
            match table_string_value(manifest, "workspace", "resolver") {
                None => findings.push(ManifestFinding {
                    rule: ManifestRule::MissingResolver,
                    detail: "[workspace] sets no resolver; Cargo defaults to \"1\"".to_string(),
                }),
                Some(v) if v != "2" && v != "3" => findings.push(ManifestFinding {
                    rule: ManifestRule::UnsupportedResolver,
                    detail: format!("[workspace] resolver = \"{v}\"; expected \"2\" or \"3\""),
                }),
                Some(_) => {}
            }
        }
        ManifestClass::Member => {
            for header in table_headers(manifest) {
                if header == "profile" || header.starts_with("profile.") {
                    findings.push(ManifestFinding {
                        rule: ManifestRule::IgnoredProfileTable,
                        detail: format!(
                            "[{header}] is ignored in a member manifest; move it to the workspace root"
                        ),
                    });
                }
                if header == "patch" || header.starts_with("patch.") {
                    findings.push(ManifestFinding {
                        rule: ManifestRule::IgnoredPatchTable,
                        detail: format!(
                            "[{header}] is ignored in a member manifest; move it to the workspace root"
                        ),
                    });
                }
            }
        }
        ManifestClass::Unknown => {}
    }
    findings
}
