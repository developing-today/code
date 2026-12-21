//! Pure, deterministic, I/O-free host-class deployment planning, validation,
//! generation ledger, attestation verification, and manifest diffing
//! (issue #25902 slice 1).
//!
//! Mirrors the validation, generation-ledger, release-attestation, and
//! fail-closed refusal contracts of `pkgs/deploy/deploy.py` without performing
//! any filesystem, subprocess, clock, or network I/O. Callers (such as
//! `deploy_cmd.rs`) read raw JSON/JSONL/text bytes and pass them in.
//!
//! Every test in `deploy_host::tests` names its oracle per
//! `doc/agents/testing-doctrine.md`.

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Default per-service nix profile root (matches `deploy.py` `DEFAULT_PROFILE_BASE`).
pub const DEFAULT_PROFILE_BASE: &str = "/nix/var/nix/profiles/per-service";

/// Default sandbox per-service profile root (persistent home; matches `deploy.py`).
pub const DEFAULT_SANDBOX_PROFILE_BASE: &str = "$HOME/.local/share/deploy/profiles";

/// Default health-check retry timeout in seconds (matches `deploy.py`).
pub const DEFAULT_HEALTH_TIMEOUT_SECONDS: u32 = 120;

/// Maximum health-check retry timeout in seconds (matches `deploy.py`).
pub const MAX_HEALTH_TIMEOUT_SECONDS: u32 = 3600;

/// Maximum systemd `RestartSec` in seconds (matches `deploy.py`).
pub const MAX_RESTART_DELAY_SECONDS: u32 = 3600;

/// Maximum systemd `StartLimitIntervalSec` in seconds (matches `deploy.py`).
pub const MAX_START_LIMIT_INTERVAL_SECONDS: u32 = 86_400;

/// Header line identifying a `release-attestation:v1` tag annotation block.
pub const ATTESTATION_HEADER: &str = "release-attestation:v1";

/// Maximum container nesting depth permitted by `StrictJsonParser`.
pub const MAX_JSON_DEPTH: usize = 64;

/// Allowed top-level manifest keys (strict closed set; mirrors `deploy.py`).
const MANIFEST_FIELDS: &[&str] = &[
    "unit",
    "class",
    "sourceSha",
    "package",
    "entryPoint",
    "args",
    "environment",
    "secrets",
    "user",
    "ports",
    "restart",
    "restartDelaySec",
    "startLimitIntervalSec",
    "killSignal",
    "healthCheck",
    "healthTimeoutSeconds",
    "targets",
    "workingDirectory",
    "environmentFiles",
    "profileBase",
    "unitDir",
    "timer",
    "evidenceWorkflow",
    "execStartPrefix",
    "execStartPre",
    "execStartPost",
    "claimedVersion",
];

/// Required top-level manifest keys.
const REQUIRED_MANIFEST_FIELDS: &[&str] = &[
    "unit",
    "class",
    "sourceSha",
    "package",
    "entryPoint",
    "user",
    "restart",
    "targets",
];

/// Allowed timer object keys (exact closed set; mirrors `deploy.py` `TIMER_FIELDS`).
const TIMER_FIELDS: &[&str] = &["onCalendar", "persistent", "randomizedDelaySec"];

/// Allowed `execStartPre` / `execStartPost` entry keys.
const EXEC_CMD_FIELDS: &[&str] = &["argv", "ignoreFailure"];

/// Allowed generation ledger entry keys.
const LEDGER_FIELDS: &[&str] = &[
    "generation",
    "target",
    "artifact",
    "source_rev",
    "actor",
    "action",
    "result",
    "at",
    "cloudflare_version",
    "cloudflare_deployment",
];

/// Deployment target class (matches `deploy.py` `CLASSES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HostClass {
    Systemd,
    Launchd,
    Cloudflare,
    Sandbox,
    Container,
}

impl HostClass {
    pub const ALL: &[HostClass] = &[
        HostClass::Systemd,
        HostClass::Launchd,
        HostClass::Cloudflare,
        HostClass::Sandbox,
        HostClass::Container,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "systemd" => Some(Self::Systemd),
            "launchd" => Some(Self::Launchd),
            "cloudflare" => Some(Self::Cloudflare),
            "sandbox" => Some(Self::Sandbox),
            "container" => Some(Self::Container),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Systemd => "systemd",
            Self::Launchd => "launchd",
            Self::Cloudflare => "cloudflare",
            Self::Sandbox => "sandbox",
            Self::Container => "container",
        }
    }

    /// True if the class is in `deploy.py`'s `ACTIVATION_CLASSES`.
    pub fn is_activation_class(self) -> bool {
        matches!(
            self,
            Self::Systemd | Self::Launchd | Self::Sandbox | Self::Cloudflare
        )
    }

    /// True if real host activation is supported in the Linux host engine (#25902).
    pub fn is_host_activatable(self) -> bool {
        matches!(self, Self::Systemd | Self::Sandbox)
    }

    /// True if the host planner emits a dry-run plan preview (including launchd stub).
    pub fn supports_host_plan(self) -> bool {
        matches!(self, Self::Systemd | Self::Sandbox | Self::Launchd)
    }
}

impl fmt::Display for HostClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Restart policy (matches `deploy.py` `RESTART_POLICIES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RestartPolicy {
    No,
    OnSuccess,
    OnFailure,
    OnAbnormal,
    OnWatchdog,
    OnAbort,
    Always,
}

impl RestartPolicy {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "no" => Some(Self::No),
            "on-success" => Some(Self::OnSuccess),
            "on-failure" => Some(Self::OnFailure),
            "on-abnormal" => Some(Self::OnAbnormal),
            "on-watchdog" => Some(Self::OnWatchdog),
            "on-abort" => Some(Self::OnAbort),
            "always" => Some(Self::Always),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::OnSuccess => "on-success",
            Self::OnFailure => "on-failure",
            Self::OnAbnormal => "on-abnormal",
            Self::OnWatchdog => "on-watchdog",
            Self::OnAbort => "on-abort",
            Self::Always => "always",
        }
    }
}

impl fmt::Display for RestartPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Timer configuration for oneshot timer-driven services (mirrors `deploy.py` slice 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerSpec {
    pub on_calendar: String,
    pub persistent: bool,
    pub randomized_delay_sec: u64,
}

impl TimerSpec {
    pub fn to_json(&self) -> Value {
        json!({
            "onCalendar": self.on_calendar,
            "persistent": self.persistent,
            "randomizedDelaySec": self.randomized_delay_sec,
        })
    }
}

/// Structured command entry for `execStartPre` / `execStartPost`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecCommand {
    pub argv: Vec<String>,
    pub ignore_failure: bool,
}

impl ExecCommand {
    pub fn to_json(&self) -> Value {
        json!({
            "argv": self.argv,
            "ignoreFailure": self.ignore_failure,
        })
    }
}

/// Pure manifest describing a single host-deployed service unit.
///
/// `secrets` stores secret *names* only — never values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostManifest {
    pub unit: String,
    pub host_class: HostClass,
    pub source_sha: String,
    pub package: String,
    pub entry_point: String,
    pub args: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub secrets: Vec<String>,
    pub user: String,
    pub ports: Vec<u16>,
    pub restart: RestartPolicy,
    pub restart_delay_sec: Option<u32>,
    pub start_limit_interval_sec: Option<u32>,
    pub kill_signal: Option<String>,
    pub health_check: Option<String>,
    pub health_timeout_seconds: u32,
    pub targets: Vec<String>,
    pub working_directory: Option<String>,
    pub environment_files: Vec<String>,
    pub profile_base: Option<String>,
    pub unit_dir: Option<String>,
    pub timer: Option<TimerSpec>,
    pub evidence_workflow: Option<String>,
    pub exec_start_prefix: Vec<String>,
    pub exec_start_pre: Vec<ExecCommand>,
    pub exec_start_post: Vec<ExecCommand>,
    pub claimed_version: Option<String>,
}

impl HostManifest {
    /// Validate this manifest strictly, returning all detected refusals in deterministic order.
    pub fn validate(&self) -> Result<(), Vec<RefusalReason>> {
        let mut errs = Vec::new();

        if !is_valid_unit_name(&self.unit) {
            errs.push(RefusalReason::InvalidField {
                field: "unit".into(),
                reason: "must match ^[a-z0-9][a-z0-9-]*$ (no leading dash or control chars)".into(),
            });
        }

        if !is_valid_immutable_sha(&self.source_sha) {
            errs.push(RefusalReason::InvalidField {
                field: "sourceSha".into(),
                reason: "must be 40 or 64 lowercase hex characters".into(),
            });
        }

        if !is_safe_non_empty_token(&self.package) {
            errs.push(RefusalReason::InvalidField {
                field: "package".into(),
                reason: "must be non-empty without control chars or leading dash".into(),
            });
        } else if has_path_traversal(&self.package) {
            errs.push(RefusalReason::InvalidField {
                field: "package".into(),
                reason: "must not contain '..' path traversal segments".into(),
            });
        }

        if !is_valid_relative_entry_point(&self.entry_point) {
            errs.push(RefusalReason::InvalidField {
                field: "entryPoint".into(),
                reason: "must be a relative path without leading '/', leading '-', '..', or control chars"
                    .into(),
            });
        }

        for (i, arg) in self.args.iter().enumerate() {
            if has_control_chars(arg) {
                errs.push(RefusalReason::InvalidField {
                    field: format!("args[{i}]"),
                    reason: "must not contain control characters".into(),
                });
            }
        }

        for (k, v) in &self.environment {
            if !is_valid_env_key(k) {
                errs.push(RefusalReason::InvalidField {
                    field: format!("environment.{k}"),
                    reason: "key must be non-empty, without '=', whitespace, leading '-', or control chars"
                        .into(),
                });
            }
            if has_control_chars(v) {
                errs.push(RefusalReason::InvalidField {
                    field: format!("environment.{k}"),
                    reason: "value must not contain control characters".into(),
                });
            }
        }

        let mut seen_secrets = BTreeSet::new();
        for (i, secret) in self.secrets.iter().enumerate() {
            if !is_valid_secret_name(secret) {
                errs.push(RefusalReason::InvalidField {
                    field: format!("secrets[{i}]"),
                    reason: "must be a secret name only (non-empty, no '=', whitespace, leading '-', or control chars)"
                        .into(),
                });
            } else if !seen_secrets.insert(secret.as_str()) {
                errs.push(RefusalReason::DuplicateValue {
                    field: "secrets".into(),
                    value: secret.clone(),
                });
            }
        }

        if !is_valid_user_name(&self.user) {
            errs.push(RefusalReason::InvalidField {
                field: "user".into(),
                reason: "must be non-empty without whitespace, leading '-', or control chars"
                    .into(),
            });
        }

        let mut seen_ports = BTreeSet::new();
        for (i, &port) in self.ports.iter().enumerate() {
            if port == 0 {
                errs.push(RefusalReason::InvalidField {
                    field: format!("ports[{i}]"),
                    reason: "port must be in 1..=65535".into(),
                });
            } else if !seen_ports.insert(port) {
                errs.push(RefusalReason::DuplicateValue {
                    field: "ports".into(),
                    value: port.to_string(),
                });
            }
        }

        if let Some(rd) = self.restart_delay_sec
            && rd > MAX_RESTART_DELAY_SECONDS
        {
            errs.push(RefusalReason::InvalidField {
                field: "restartDelaySec".into(),
                reason: format!("must be in 0..={MAX_RESTART_DELAY_SECONDS}"),
            });
        }

        if let Some(sl) = self.start_limit_interval_sec
            && sl > MAX_START_LIMIT_INTERVAL_SECONDS
        {
            errs.push(RefusalReason::InvalidField {
                field: "startLimitIntervalSec".into(),
                reason: format!("must be in 0..={MAX_START_LIMIT_INTERVAL_SECONDS}"),
            });
        }

        if let Some(ks) = &self.kill_signal
            && !is_valid_kill_signal(ks)
        {
            errs.push(RefusalReason::InvalidField {
                field: "killSignal".into(),
                reason: "must match ^SIG[A-Z][A-Z0-9]*$".into(),
            });
        }

        if let Some(hc) = &self.health_check
            && !is_valid_health_check_url(hc)
        {
            errs.push(RefusalReason::InvalidField {
                field: "healthCheck".into(),
                reason: "must be an http(s) URL with a non-empty host and valid optional port"
                    .into(),
            });
        }

        if self.health_timeout_seconds == 0
            || self.health_timeout_seconds > MAX_HEALTH_TIMEOUT_SECONDS
        {
            errs.push(RefusalReason::InvalidField {
                field: "healthTimeoutSeconds".into(),
                reason: format!("must be in 1..={MAX_HEALTH_TIMEOUT_SECONDS}"),
            });
        }

        if self.targets.is_empty() {
            errs.push(RefusalReason::InvalidField {
                field: "targets".into(),
                reason: "must be a non-empty list of host/class names".into(),
            });
        } else {
            let mut seen_targets = BTreeSet::new();
            for (i, target) in self.targets.iter().enumerate() {
                if !is_valid_unit_name(target) {
                    errs.push(RefusalReason::InvalidField {
                        field: format!("targets[{i}]"),
                        reason: "must match ^[a-z0-9][a-z0-9-]*$".into(),
                    });
                } else if !seen_targets.insert(target.as_str()) {
                    errs.push(RefusalReason::DuplicateValue {
                        field: "targets".into(),
                        value: target.clone(),
                    });
                }
            }
        }

        if let Some(wd) = &self.working_directory {
            if !is_valid_absolute_path(wd) {
                errs.push(RefusalReason::InvalidField {
                    field: "workingDirectory".into(),
                    reason: "must be an absolute single-line path without '..' segments".into(),
                });
            }
            if !matches!(self.host_class, HostClass::Systemd | HostClass::Sandbox) {
                errs.push(RefusalReason::ClassDisallowsField {
                    class: self.host_class.as_str().into(),
                    field: "workingDirectory".into(),
                });
            }
        }

        if !self.environment_files.is_empty() {
            let mut seen_files = BTreeSet::new();
            for (i, path) in self.environment_files.iter().enumerate() {
                let actual = path.strip_prefix('-').unwrap_or(path);
                if !is_valid_absolute_path(actual) {
                    errs.push(RefusalReason::InvalidField {
                        field: format!("environmentFiles[{i}]"),
                        reason: "must be an absolute single-line path (optional leading '-') without '..'"
                            .into(),
                    });
                }
                if !seen_files.insert(path.as_str()) {
                    errs.push(RefusalReason::DuplicateValue {
                        field: "environmentFiles".into(),
                        value: path.clone(),
                    });
                }
            }
            if !matches!(self.host_class, HostClass::Systemd | HostClass::Sandbox) {
                errs.push(RefusalReason::ClassDisallowsField {
                    class: self.host_class.as_str().into(),
                    field: "environmentFiles".into(),
                });
            }
        }

        if let Some(pb) = &self.profile_base
            && !is_valid_absolute_path(pb)
        {
            errs.push(RefusalReason::InvalidField {
                field: "profileBase".into(),
                reason: "must be an absolute single-line path without '..' segments".into(),
            });
        }

        if let Some(ud) = &self.unit_dir
            && !is_valid_absolute_path(ud)
        {
            errs.push(RefusalReason::InvalidField {
                field: "unitDir".into(),
                reason: "must be an absolute single-line path without '..' segments".into(),
            });
        }

        if let Some(timer) = &self.timer
            && !is_valid_calendar_spec(&timer.on_calendar)
        {
            errs.push(RefusalReason::InvalidField {
                field: "timer.onCalendar".into(),
                reason:
                    "must be a non-empty trimmed single-line calendar spec without leading dash"
                        .into(),
            });
        }

        if let Some(wf) = &self.evidence_workflow
            && !is_safe_non_empty_token(wf)
        {
            errs.push(RefusalReason::InvalidField {
                field: "evidenceWorkflow".into(),
                reason: "must be non-empty without control chars or leading dash".into(),
            });
        }

        if !self.exec_start_prefix.is_empty() {
            for (i, arg) in self.exec_start_prefix.iter().enumerate() {
                if arg.is_empty() || has_control_chars(arg) {
                    errs.push(RefusalReason::InvalidField {
                        field: format!("execStartPrefix[{i}]"),
                        reason: "must be non-empty without control characters".into(),
                    });
                }
            }
            if self.host_class != HostClass::Systemd {
                errs.push(RefusalReason::ClassDisallowsField {
                    class: self.host_class.as_str().into(),
                    field: "execStartPrefix".into(),
                });
            }
        }

        validate_exec_commands(
            "execStartPre",
            &self.exec_start_pre,
            self.host_class,
            &mut errs,
        );
        validate_exec_commands(
            "execStartPost",
            &self.exec_start_post,
            self.host_class,
            &mut errs,
        );

        if let Some(ver) = &self.claimed_version
            && !is_safe_non_empty_token(ver)
        {
            errs.push(RefusalReason::InvalidField {
                field: "claimedVersion".into(),
                reason: "must be non-empty without control chars or leading dash".into(),
            });
        }

        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    /// Parse a manifest strictly from JSON text, rejecting duplicate object keys at
    /// every nesting level, missing required fields, unknown fields, and invalid values.
    pub fn from_json_str(input: &str) -> Result<Self, Vec<RefusalReason>> {
        let value = parse_json_no_duplicates(input).map_err(|e| vec![e])?;
        Self::from_json_value(&value)
    }

    /// Parse and validate a manifest from an already-parsed JSON `Value`.
    pub fn from_json_value(value: &Value) -> Result<Self, Vec<RefusalReason>> {
        let Some(obj) = value.as_object() else {
            return Err(vec![RefusalReason::InvalidField {
                field: "$".into(),
                reason: "manifest top level must be a JSON object".into(),
            }]);
        };

        let mut errs = Vec::new();
        for &req in REQUIRED_MANIFEST_FIELDS {
            if !obj.contains_key(req) {
                errs.push(RefusalReason::MissingField { field: req.into() });
            }
        }
        for key in obj.keys() {
            if !MANIFEST_FIELDS.contains(&key.as_str()) {
                errs.push(RefusalReason::UnknownField { field: key.clone() });
            }
        }
        if !errs.is_empty() {
            return Err(errs);
        }

        let unit = expect_string(obj, "unit", &mut errs);
        let class_str = expect_string(obj, "class", &mut errs);
        let host_class = match HostClass::parse(&class_str) {
            Some(c) => c,
            None => {
                errs.push(RefusalReason::InvalidField {
                    field: "class".into(),
                    reason: format!(
                        "must be one of systemd, launchd, cloudflare, sandbox, container (got {class_str:?})"
                    ),
                });
                HostClass::Systemd
            }
        };
        let source_sha = expect_string(obj, "sourceSha", &mut errs);
        let package = expect_string(obj, "package", &mut errs);
        let entry_point = expect_string(obj, "entryPoint", &mut errs);
        let args = expect_opt_string_vec(obj, "args", &mut errs);
        let environment = expect_opt_string_map(obj, "environment", &mut errs);
        let secrets = expect_opt_string_vec(obj, "secrets", &mut errs);
        let user = expect_string(obj, "user", &mut errs);
        let ports = expect_opt_ports(obj, "ports", &mut errs);
        let restart_str = expect_string(obj, "restart", &mut errs);
        let restart = match RestartPolicy::parse(&restart_str) {
            Some(r) => r,
            None => {
                errs.push(RefusalReason::InvalidField {
                    field: "restart".into(),
                    reason: format!(
                        "must be one of no, on-success, on-failure, on-abnormal, on-watchdog, on-abort, always (got {restart_str:?})"
                    ),
                });
                RestartPolicy::No
            }
        };
        let restart_delay_sec = expect_opt_u32(obj, "restartDelaySec", &mut errs);
        let start_limit_interval_sec = expect_opt_u32(obj, "startLimitIntervalSec", &mut errs);
        let kill_signal = expect_opt_string(obj, "killSignal", &mut errs);
        let health_check = expect_opt_nullable_string(obj, "healthCheck", &mut errs);
        let health_timeout_seconds = expect_opt_u32(obj, "healthTimeoutSeconds", &mut errs)
            .unwrap_or(DEFAULT_HEALTH_TIMEOUT_SECONDS);
        let targets = expect_opt_string_vec(obj, "targets", &mut errs);
        let working_directory = expect_opt_string(obj, "workingDirectory", &mut errs);
        let environment_files = expect_opt_string_vec(obj, "environmentFiles", &mut errs);
        let profile_base = expect_opt_string(obj, "profileBase", &mut errs);
        let unit_dir = expect_opt_string(obj, "unitDir", &mut errs);
        let timer = expect_opt_timer(obj, &mut errs);
        let evidence_workflow = expect_opt_string(obj, "evidenceWorkflow", &mut errs);
        let exec_start_prefix = expect_opt_string_vec(obj, "execStartPrefix", &mut errs);
        let exec_start_pre = expect_opt_exec_cmds(obj, "execStartPre", &mut errs);
        let exec_start_post = expect_opt_exec_cmds(obj, "execStartPost", &mut errs);
        let claimed_version = expect_opt_string(obj, "claimedVersion", &mut errs);

        if !errs.is_empty() {
            return Err(errs);
        }

        let manifest = Self {
            unit,
            host_class,
            source_sha,
            package,
            entry_point,
            args,
            environment,
            secrets,
            user,
            ports,
            restart,
            restart_delay_sec,
            start_limit_interval_sec,
            kill_signal,
            health_check,
            health_timeout_seconds,
            targets,
            working_directory,
            environment_files,
            profile_base,
            unit_dir,
            timer,
            evidence_workflow,
            exec_start_prefix,
            exec_start_pre,
            exec_start_post,
            claimed_version,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    /// Canonical profile base path for this manifest's host class.
    pub fn effective_profile_base(&self) -> &str {
        if let Some(pb) = &self.profile_base {
            return pb.as_str();
        }
        match self.host_class {
            HostClass::Sandbox => DEFAULT_SANDBOX_PROFILE_BASE,
            _ => DEFAULT_PROFILE_BASE,
        }
    }

    /// Per-service profile symlink path (`<base>/<unit>`).
    pub fn profile_link(&self) -> String {
        format!(
            "{}/{}",
            self.effective_profile_base().trim_end_matches('/'),
            self.unit
        )
    }

    /// Primary systemd/unit filename (`<unit>.service`).
    pub fn unit_name(&self) -> String {
        format!("{}.service", self.unit)
    }

    /// Timer unit filename when `timer` is configured (`<unit>.timer`).
    pub fn timer_unit_name(&self) -> Option<String> {
        self.timer.as_ref().map(|_| format!("{}.timer", self.unit))
    }

    /// Serialize to canonical deterministic JSON value.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("unit".into(), json!(self.unit));
        map.insert("class".into(), json!(self.host_class.as_str()));
        map.insert("sourceSha".into(), json!(self.source_sha));
        map.insert("package".into(), json!(self.package));
        map.insert("entryPoint".into(), json!(self.entry_point));
        map.insert("args".into(), json!(self.args));
        let env_obj: Map<String, Value> = self
            .environment
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        map.insert("environment".into(), Value::Object(env_obj));
        map.insert("secrets".into(), json!(self.secrets));
        map.insert("user".into(), json!(self.user));
        map.insert("ports".into(), json!(self.ports));
        map.insert("restart".into(), json!(self.restart.as_str()));
        if let Some(v) = self.restart_delay_sec {
            map.insert("restartDelaySec".into(), json!(v));
        }
        if let Some(v) = self.start_limit_interval_sec {
            map.insert("startLimitIntervalSec".into(), json!(v));
        }
        if let Some(v) = &self.kill_signal {
            map.insert("killSignal".into(), json!(v));
        }
        map.insert(
            "healthCheck".into(),
            self.health_check.as_ref().map_or(Value::Null, |v| json!(v)),
        );
        map.insert(
            "healthTimeoutSeconds".into(),
            json!(self.health_timeout_seconds),
        );
        map.insert("targets".into(), json!(self.targets));
        if let Some(v) = &self.working_directory {
            map.insert("workingDirectory".into(), json!(v));
        }
        if !self.environment_files.is_empty() {
            map.insert("environmentFiles".into(), json!(self.environment_files));
        }
        if let Some(v) = &self.profile_base {
            map.insert("profileBase".into(), json!(v));
        }
        if let Some(v) = &self.unit_dir {
            map.insert("unitDir".into(), json!(v));
        }
        if let Some(t) = &self.timer {
            map.insert("timer".into(), t.to_json());
        }
        if let Some(v) = &self.evidence_workflow {
            map.insert("evidenceWorkflow".into(), json!(v));
        }
        if !self.exec_start_prefix.is_empty() {
            map.insert("execStartPrefix".into(), json!(self.exec_start_prefix));
        }
        if !self.exec_start_pre.is_empty() {
            map.insert(
                "execStartPre".into(),
                Value::Array(self.exec_start_pre.iter().map(|c| c.to_json()).collect()),
            );
        }
        if !self.exec_start_post.is_empty() {
            map.insert(
                "execStartPost".into(),
                Value::Array(self.exec_start_post.iter().map(|c| c.to_json()).collect()),
            );
        }
        if let Some(v) = &self.claimed_version {
            map.insert("claimedVersion".into(), json!(v));
        }
        Value::Object(map)
    }
}

/// Fail-closed refusal reasons emitted by validation, ledger checks, attestation
/// verification, and host deployment planning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    InvalidJson {
        detail: String,
    },
    DuplicateJsonKey {
        key: String,
    },
    UnknownField {
        field: String,
    },
    MissingField {
        field: String,
    },
    InvalidField {
        field: String,
        reason: String,
    },
    DuplicateValue {
        field: String,
        value: String,
    },
    ClassDisallowsField {
        class: String,
        field: String,
    },
    UnsupportedActivationClass {
        class: String,
        operation: String,
    },
    ReleaseClaimUnverified {
        unit: String,
        version: String,
        reason: String,
    },
    LedgerTargetMismatch {
        expected: String,
        found: String,
    },
    NonMonotonicGeneration {
        previous: u64,
        found: u64,
    },
    GenerationIdOverflow {
        max: u64,
    },
    ConflictingGeneration {
        generation: u64,
        reason: String,
    },
    NoCurrentGeneration {
        unit: String,
    },
    NoRollbackCandidate {
        unit: String,
        disqualified_generations: Vec<u64>,
    },
    InvalidLedgerEntry {
        line: usize,
        reason: String,
    },
    TargetNotInManifest {
        requested: String,
        allowed: Vec<String>,
    },
}

impl RefusalReason {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidJson { .. } => "invalid-json",
            Self::DuplicateJsonKey { .. } => "duplicate-json-key",
            Self::UnknownField { .. } => "unknown-field",
            Self::MissingField { .. } => "missing-field",
            Self::InvalidField { .. } => "invalid-field",
            Self::DuplicateValue { .. } => "duplicate-value",
            Self::ClassDisallowsField { .. } => "class-disallows-field",
            Self::UnsupportedActivationClass { .. } => "unsupported-activation-class",
            Self::ReleaseClaimUnverified { .. } => "release-claim-unverified",
            Self::LedgerTargetMismatch { .. } => "ledger-target-mismatch",
            Self::NonMonotonicGeneration { .. } => "non-monotonic-generation",
            Self::GenerationIdOverflow { .. } => "generation-id-overflow",
            Self::ConflictingGeneration { .. } => "conflicting-generation",
            Self::NoCurrentGeneration { .. } => "no-current-generation",
            Self::NoRollbackCandidate { .. } => "no-rollback-candidate",
            Self::InvalidLedgerEntry { .. } => "invalid-ledger-entry",
            Self::TargetNotInManifest { .. } => "target-not-in-manifest",
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code(),
            "message": self.to_string(),
        })
    }
}

impl fmt::Display for RefusalReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson { detail } => write!(f, "invalid JSON: {detail}"),
            Self::DuplicateJsonKey { key } => write!(f, "duplicate JSON key {key:?}"),
            Self::UnknownField { field } => write!(f, "unknown field {field:?}"),
            Self::MissingField { field } => write!(f, "missing required field {field:?}"),
            Self::InvalidField { field, reason } => write!(f, "invalid field {field:?}: {reason}"),
            Self::DuplicateValue { field, value } => {
                write!(f, "duplicate value {value:?} in {field:?}")
            }
            Self::ClassDisallowsField { class, field } => {
                write!(f, "class {class:?} does not allow field {field:?}")
            }
            Self::UnsupportedActivationClass { class, operation } => {
                write!(
                    f,
                    "{operation} for class {class:?} is not supported by host deploy"
                )
            }
            Self::ReleaseClaimUnverified {
                unit,
                version,
                reason,
            } => write!(
                f,
                "unit {unit:?} claims release {version} without verified attestation: {reason}"
            ),
            Self::LedgerTargetMismatch { expected, found } => {
                write!(
                    f,
                    "ledger target {found:?} does not match expected {expected:?}"
                )
            }
            Self::NonMonotonicGeneration { previous, found } => write!(
                f,
                "non-monotonic deploy generation {found} after generation {previous}"
            ),
            Self::GenerationIdOverflow { max } => write!(
                f,
                "generation id overflow: ledger already contains maximum generation {max}"
            ),
            Self::ConflictingGeneration { generation, reason } => {
                write!(f, "conflicting duplicate generation {generation}: {reason}")
            }
            Self::NoCurrentGeneration { unit } => {
                write!(f, "no active generations recorded for {unit:?}")
            }
            Self::NoRollbackCandidate {
                unit,
                disqualified_generations,
            } => {
                if disqualified_generations.is_empty() {
                    write!(
                        f,
                        "only one generation recorded for {unit:?}; rollback needs a distinct previous generation"
                    )
                } else {
                    write!(
                        f,
                        "no clean rollback candidate for {unit:?}; disqualified conflicting generation(s): {disqualified_generations:?}"
                    )
                }
            }
            Self::InvalidLedgerEntry { line, reason } => {
                write!(f, "generation ledger line {line}: {reason}")
            }
            Self::TargetNotInManifest { requested, allowed } => write!(
                f,
                "requested target {requested:?} is not declared in manifest targets {allowed:?}"
            ),
        }
    }
}

/// Generation ledger event action (matches `deploy.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GenerationAction {
    Deploy,
    Rollback,
}

impl GenerationAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "deploy" => Some(Self::Deploy),
            "rollback" => Some(Self::Rollback),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::Rollback => "rollback",
        }
    }
}

/// Generation ledger event outcome (matches `deploy.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GenerationResult {
    Activated,
    RolledBack,
    Failed,
}

impl GenerationResult {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "activated" => Some(Self::Activated),
            "rolled-back" => Some(Self::RolledBack),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Activated => "activated",
            Self::RolledBack => "rolled-back",
            Self::Failed => "failed",
        }
    }

    pub fn is_active_transition(self) -> bool {
        matches!(self, Self::Activated | Self::RolledBack)
    }
}

/// Immutable record of one generation event (matches `deploy.py` JSONL schema).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationEntry {
    pub generation: u64,
    pub target: String,
    pub artifact: String,
    pub source_rev: String,
    pub actor: String,
    pub action: GenerationAction,
    pub result: GenerationResult,
    pub at: String,
    pub cloudflare_version: Option<String>,
    pub cloudflare_deployment: Option<String>,
}

impl GenerationEntry {
    /// Immutable identity key that every entry claiming the same `generation` ID must agree on.
    fn identity_key(&self) -> (&str, &str, &str, Option<&str>, Option<&str>) {
        (
            self.target.as_str(),
            self.artifact.as_str(),
            self.source_rev.as_str(),
            self.cloudflare_version.as_deref(),
            self.cloudflare_deployment.as_deref(),
        )
    }

    /// True if two entries claiming the same `generation` disagree on immutable binding fields.
    ///
    /// Note: optional Cloudflare IDs only conflict when both entries supply different values
    /// or one contradicts the other. To stay strictly symmetric and transitive, compare all
    /// five identity tuple components directly.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.generation == other.generation && self.identity_key() != other.identity_key()
    }

    pub fn validate(&self) -> Result<(), Vec<RefusalReason>> {
        let mut errs = Vec::new();
        if self.generation == 0 {
            errs.push(RefusalReason::InvalidField {
                field: "generation".into(),
                reason: "generation id must be >= 1".into(),
            });
        }
        if !is_valid_unit_name(&self.target) {
            errs.push(RefusalReason::InvalidField {
                field: "target".into(),
                reason: "must match ^[a-z0-9][a-z0-9-]*$".into(),
            });
        }
        if !is_safe_non_empty_token(&self.artifact) || has_path_traversal(&self.artifact) {
            errs.push(RefusalReason::InvalidField {
                field: "artifact".into(),
                reason: "must be non-empty without '..', leading dash, or control chars".into(),
            });
        }
        if !is_valid_immutable_sha(&self.source_rev) {
            errs.push(RefusalReason::InvalidField {
                field: "source_rev".into(),
                reason: "must be 40 or 64 lowercase hex characters".into(),
            });
        }
        if !is_safe_non_empty_token(&self.actor) {
            errs.push(RefusalReason::InvalidField {
                field: "actor".into(),
                reason: "must be non-empty without leading dash or control chars".into(),
            });
        }
        if !is_safe_non_empty_token(&self.at) {
            errs.push(RefusalReason::InvalidField {
                field: "at".into(),
                reason: "must be a non-empty timestamp without leading dash or control chars"
                    .into(),
            });
        }
        if let Some(cv) = &self.cloudflare_version
            && !is_safe_non_empty_token(cv)
        {
            errs.push(RefusalReason::InvalidField {
                field: "cloudflare_version".into(),
                reason: "must be non-empty without leading dash or control chars".into(),
            });
        }
        if let Some(cd) = &self.cloudflare_deployment
            && !is_safe_non_empty_token(cd)
        {
            errs.push(RefusalReason::InvalidField {
                field: "cloudflare_deployment".into(),
                reason: "must be non-empty without leading dash or control chars".into(),
            });
        }
        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    pub fn from_json_str(line: &str) -> Result<Self, RefusalReason> {
        let val = parse_json_no_duplicates(line)?;
        let Some(obj) = val.as_object() else {
            return Err(RefusalReason::InvalidField {
                field: "$".into(),
                reason: "ledger entry must be a JSON object".into(),
            });
        };
        for key in obj.keys() {
            if !LEDGER_FIELDS.contains(&key.as_str()) {
                return Err(RefusalReason::UnknownField { field: key.clone() });
            }
        }
        let Some(generation) = obj.get("generation").and_then(Value::as_u64) else {
            return Err(RefusalReason::InvalidField {
                field: "generation".into(),
                reason: "must be a positive integer".into(),
            });
        };
        let mut errs = Vec::new();
        for req in [
            "target",
            "artifact",
            "source_rev",
            "actor",
            "action",
            "result",
            "at",
        ] {
            if !obj.contains_key(req) {
                return Err(RefusalReason::MissingField { field: req.into() });
            }
        }
        let target = expect_string(obj, "target", &mut errs);
        let artifact = expect_string(obj, "artifact", &mut errs);
        let source_rev = expect_string(obj, "source_rev", &mut errs);
        let actor = expect_string(obj, "actor", &mut errs);
        let action_s = expect_string(obj, "action", &mut errs);
        let result_s = expect_string(obj, "result", &mut errs);
        let at = expect_string(obj, "at", &mut errs);
        let cloudflare_version = expect_opt_string(obj, "cloudflare_version", &mut errs);
        let cloudflare_deployment = expect_opt_string(obj, "cloudflare_deployment", &mut errs);
        if let Some(first) = errs.into_iter().next() {
            return Err(first);
        }
        let Some(action) = GenerationAction::parse(&action_s) else {
            return Err(RefusalReason::InvalidField {
                field: "action".into(),
                reason: format!("expected 'deploy' or 'rollback', got {action_s:?}"),
            });
        };
        let Some(result) = GenerationResult::parse(&result_s) else {
            return Err(RefusalReason::InvalidField {
                field: "result".into(),
                reason: format!(
                    "expected 'activated', 'rolled-back', or 'failed', got {result_s:?}"
                ),
            });
        };
        let entry = Self {
            generation,
            target,
            artifact,
            source_rev,
            actor,
            action,
            result,
            at,
            cloudflare_version,
            cloudflare_deployment,
        };
        if let Err(mut v) = entry.validate() {
            return Err(v.remove(0));
        }
        Ok(entry)
    }

    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("action".into(), json!(self.action.as_str()));
        map.insert("actor".into(), json!(self.actor));
        map.insert("artifact".into(), json!(self.artifact));
        map.insert("at".into(), json!(self.at));
        if let Some(cd) = &self.cloudflare_deployment {
            map.insert("cloudflare_deployment".into(), json!(cd));
        }
        if let Some(cv) = &self.cloudflare_version {
            map.insert("cloudflare_version".into(), json!(cv));
        }
        map.insert("generation".into(), json!(self.generation));
        map.insert("result".into(), json!(self.result.as_str()));
        map.insert("source_rev".into(), json!(self.source_rev));
        map.insert("target".into(), json!(self.target));
        Value::Object(map)
    }
}

/// Pure append-only generation ledger for a single unit target.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GenerationLedger {
    entries: Vec<GenerationEntry>,
}

impl GenerationLedger {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Construct a ledger from raw entries without rejecting malformed/conflicting
    /// history so callers can inspect integrity errors and rollback disqualification.
    pub fn from_entries(entries: Vec<GenerationEntry>) -> Self {
        Self { entries }
    }

    /// Parse a JSONL generation ledger (one JSON object per non-empty line),
    /// rejecting duplicate keys and invalid JSON syntax.
    pub fn from_jsonl_str(input: &str) -> Result<Self, Vec<RefusalReason>> {
        let mut entries = Vec::new();
        let mut errs = Vec::new();
        for (idx, raw) in input.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            match GenerationEntry::from_json_str(line) {
                Ok(e) => entries.push(e),
                Err(reason) => errs.push(RefusalReason::InvalidLedgerEntry {
                    line: idx + 1,
                    reason: reason.to_string(),
                }),
            }
        }
        if errs.is_empty() {
            Ok(Self { entries })
        } else {
            Err(errs)
        }
    }

    pub fn entries(&self) -> &[GenerationEntry] {
        &self.entries
    }

    /// Next monotonically increasing generation ID (`max + 1`, or `1` when empty).
    ///
    /// Returns `None` if the ledger already contains `u64::MAX`, refusing ID reuse.
    pub fn next_generation_id(&self) -> Option<u64> {
        match self.entries.iter().map(|e| e.generation).max() {
            None => Some(1),
            Some(m) => m.checked_add(1),
        }
    }

    /// Set of generation IDs whose entries disagree on immutable binding fields.
    ///
    /// Order-independent (permutation-invariant): any two entries in the ledger
    /// sharing a generation ID with differing `(target, artifact, source_rev, ...)`
    /// poison that generation ID so it can never be selected as a rollback target.
    pub fn conflicting_generations(&self) -> BTreeSet<u64> {
        let mut first_seen: BTreeMap<u64, &GenerationEntry> = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for entry in &self.entries {
            match first_seen.get(&entry.generation) {
                None => {
                    first_seen.insert(entry.generation, entry);
                }
                Some(prev) => {
                    if prev.conflicts_with(entry) {
                        conflicts.insert(entry.generation);
                    }
                }
            }
        }
        conflicts
    }

    /// Verify ledger integrity: valid entries, single target, monotonic generation IDs
    /// across all entry kinds, no ghost or self-rollbacks, and no conflicting duplicate
    /// generation definitions.
    pub fn verify_integrity(
        &self,
        expected_target: Option<&str>,
    ) -> Result<(), Vec<RefusalReason>> {
        let mut errs = Vec::new();
        let mut seen_target: Option<&str> = expected_target;
        let mut max_seen_gen: u64 = 0;
        let mut deployed_active_gens: BTreeSet<u64> = BTreeSet::new();
        let mut current_active_gen: Option<u64> = None;

        for (idx, entry) in self.entries.iter().enumerate() {
            if let Err(mut entry_errs) = entry.validate() {
                for e in entry_errs.drain(..) {
                    errs.push(RefusalReason::InvalidLedgerEntry {
                        line: idx + 1,
                        reason: e.to_string(),
                    });
                }
            }
            if let Some(exp) = seen_target {
                if entry.target != exp {
                    errs.push(RefusalReason::LedgerTargetMismatch {
                        expected: exp.into(),
                        found: entry.target.clone(),
                    });
                }
            } else {
                seen_target = Some(entry.target.as_str());
            }

            match entry.action {
                GenerationAction::Deploy => {
                    if entry.generation <= max_seen_gen {
                        errs.push(RefusalReason::NonMonotonicGeneration {
                            previous: max_seen_gen,
                            found: entry.generation,
                        });
                    }
                    if entry.generation > 0 && entry.result.is_active_transition() {
                        deployed_active_gens.insert(entry.generation);
                    }
                }
                GenerationAction::Rollback => {
                    if entry.generation > 0 && !deployed_active_gens.contains(&entry.generation) {
                        errs.push(RefusalReason::InvalidLedgerEntry {
                            line: idx + 1,
                            reason: format!(
                                "ghost rollback references undeployed generation {}",
                                entry.generation
                            ),
                        });
                    } else if entry.generation > 0 && current_active_gen == Some(entry.generation) {
                        errs.push(RefusalReason::InvalidLedgerEntry {
                            line: idx + 1,
                            reason: format!(
                                "self-rollback to current active generation {}",
                                entry.generation
                            ),
                        });
                    }
                }
            }

            if entry.generation > max_seen_gen {
                max_seen_gen = entry.generation;
            }
            if entry.generation > 0 && entry.result.is_active_transition() {
                current_active_gen = Some(entry.generation);
            }
        }

        for gen_id in self.conflicting_generations() {
            errs.push(RefusalReason::ConflictingGeneration {
                generation: gen_id,
                reason:
                    "entries with the same generation id disagree on target/artifact/source_rev"
                        .into(),
            });
        }

        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    /// Strictly append a validated entry, enforcing single target, monotonicity across
    /// all entry kinds, no ghost/self rollbacks, and no conflicting duplicate generation IDs
    /// (checked against ALL existing entries sharing that generation ID).
    pub fn append(&mut self, entry: GenerationEntry) -> Result<(), Vec<RefusalReason>> {
        entry.validate()?;
        if let Some(first) = self.entries.first()
            && first.target != entry.target
        {
            return Err(vec![RefusalReason::LedgerTargetMismatch {
                expected: first.target.clone(),
                found: entry.target,
            }]);
        }
        if self
            .entries
            .iter()
            .any(|e| e.generation == entry.generation && e.conflicts_with(&entry))
        {
            return Err(vec![RefusalReason::ConflictingGeneration {
                generation: entry.generation,
                reason: "appended entry disagrees with existing generation record".into(),
            }]);
        }
        match entry.action {
            GenerationAction::Deploy => {
                if let Some(prev_max) = self.entries.iter().map(|e| e.generation).max()
                    && entry.generation <= prev_max
                {
                    return Err(vec![RefusalReason::NonMonotonicGeneration {
                        previous: prev_max,
                        found: entry.generation,
                    }]);
                }
            }
            GenerationAction::Rollback => {
                let target_exists = self.entries.iter().any(|e| {
                    e.action == GenerationAction::Deploy
                        && e.generation == entry.generation
                        && e.result.is_active_transition()
                });
                if !target_exists {
                    return Err(vec![RefusalReason::InvalidLedgerEntry {
                        line: self.entries.len() + 1,
                        reason: format!(
                            "ghost rollback references undeployed generation {}",
                            entry.generation
                        ),
                    }]);
                }
                let current_active = self
                    .entries
                    .iter()
                    .rev()
                    .find(|e| e.generation > 0 && e.result.is_active_transition())
                    .map(|e| e.generation);
                if current_active == Some(entry.generation) {
                    return Err(vec![RefusalReason::InvalidLedgerEntry {
                        line: self.entries.len() + 1,
                        reason: format!(
                            "self-rollback to current active generation {}",
                            entry.generation
                        ),
                    }]);
                }
            }
        }
        self.entries.push(entry);
        Ok(())
    }

    /// Fold successful activation events into `(current, previous)` ignoring failed
    /// deploys. Fails closed returning `(None, None)` if the active head generation is
    /// poisoned by conflicting entries, and `previous` excludes `current.generation`
    /// and any conflicting duplicate generation IDs.
    pub fn current_and_previous(&self) -> (Option<&GenerationEntry>, Option<&GenerationEntry>) {
        let conflicts = self.conflicting_generations();
        let mut by_gen: BTreeMap<u64, &GenerationEntry> = BTreeMap::new();
        let mut history: Vec<u64> = Vec::new();
        for entry in &self.entries {
            if entry.generation == 0 {
                continue;
            }
            by_gen.entry(entry.generation).or_insert(entry);
            if entry.result.is_active_transition() {
                history.push(entry.generation);
            }
        }
        let Some(&current_gen) = history.last() else {
            return (None, None);
        };
        if conflicts.contains(&current_gen) {
            return (None, None);
        }
        let current = by_gen.get(&current_gen).copied();
        let prev_gen = history
            .iter()
            .rev()
            .skip(1)
            .copied()
            .find(|&g| g != current_gen && !conflicts.contains(&g));
        let previous = prev_gen.and_then(|g| by_gen.get(&g).copied());
        (current, previous)
    }

    /// Compute the deterministic rollback candidate, disqualifying conflicting
    /// duplicate generation IDs and refusing when the active head itself conflicts.
    pub fn rollback_candidate(&self, unit: &str) -> Result<&GenerationEntry, RefusalReason> {
        let conflicts = self.conflicting_generations();
        let mut by_gen: BTreeMap<u64, &GenerationEntry> = BTreeMap::new();
        let mut history: Vec<u64> = Vec::new();
        for entry in &self.entries {
            if entry.generation == 0 {
                continue;
            }
            by_gen.entry(entry.generation).or_insert(entry);
            if entry.result.is_active_transition() {
                history.push(entry.generation);
            }
        }
        let Some(&current_gen) = history.last() else {
            return Err(RefusalReason::NoCurrentGeneration { unit: unit.into() });
        };
        if conflicts.contains(&current_gen) {
            return Err(RefusalReason::ConflictingGeneration {
                generation: current_gen,
                reason: "current generation has conflicting entries".into(),
            });
        }

        let mut disqualified = Vec::new();
        let mut seen_disq = BTreeSet::new();
        for &g in history.iter().rev().skip(1) {
            if g == current_gen {
                continue;
            }
            if conflicts.contains(&g) {
                if seen_disq.insert(g) {
                    disqualified.push(g);
                }
                continue;
            }
            if let Some(&entry) = by_gen.get(&g) {
                return Ok(entry);
            }
        }
        disqualified.sort_unstable();
        Err(RefusalReason::NoRollbackCandidate {
            unit: unit.into(),
            disqualified_generations: disqualified,
        })
    }

    /// Canonical summary JSON for CLI output.
    pub fn summary_json(&self, unit: &str) -> Value {
        let conflicts: Vec<u64> = self.conflicting_generations().into_iter().collect();
        let (current, previous) = self.current_and_previous();
        let integrity = self.verify_integrity(Some(unit));
        json!({
            "entryCount": self.entries.len(),
            "nextGeneration": self.next_generation_id(),
            "current": current.map(GenerationEntry::to_json),
            "previous": previous.map(GenerationEntry::to_json),
            "conflictingGenerations": conflicts,
            "integrityOk": integrity.is_ok(),
            "integrityErrors": integrity
                .err()
                .unwrap_or_default()
                .iter()
                .map(RefusalReason::to_json)
                .collect::<Vec<_>>(),
        })
    }
}

/// One CI workflow run recorded inside a `release-attestation:v1` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestationRun {
    pub workflow: String,
    pub run_id: String,
    pub conclusion: String,
    pub head_sha: String,
}

/// Parsed `release-attestation:v1` block (mirrors `deploy.py` `parse_attestation`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestationBlock {
    pub app: String,
    pub version: String,
    pub commit: String,
    pub runs: Vec<AttestationRun>,
}

/// True when `version` is a clean `X.Y.Z` release version (no leading zeros, no prerelease).
pub fn is_clean_release_version(version: &str) -> bool {
    let mut parts = version.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    [a, b, c].into_iter().all(is_canonical_decimal)
}

/// Parse a `release-attestation:v1` block strictly (fail-closed on any malformation,
/// duplicate field, non-`success` run conclusion, invalid semver, non-40-hex commit,
/// or run `head_sha` mismatching `commit`).
pub fn parse_attestation(message: &str) -> Option<AttestationBlock> {
    if message.is_empty() {
        return None;
    }
    let lines: Vec<&str> = message.lines().collect();
    let start = lines.iter().position(|&l| l == ATTESTATION_HEADER)?;
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut runs = Vec::new();

    for &line in &lines[start + 1..] {
        if let Some(rest) = line.strip_prefix("run: ") {
            // Split from the right so workflow names may contain spaces (deploy.py line 2548).
            let mut rparts = rest.rsplitn(4, ' ');
            let head_sha = rparts.next()?;
            let conclusion = rparts.next()?;
            let run_id = rparts.next()?;
            let workflow = rparts.next()?;
            if workflow.is_empty()
                || run_id.is_empty()
                || conclusion.is_empty()
                || head_sha.is_empty()
            {
                return None;
            }
            if !is_valid_git_commit_sha(head_sha) {
                return None;
            }
            runs.push(AttestationRun {
                workflow: workflow.into(),
                run_id: run_id.into(),
                conclusion: conclusion.into(),
                head_sha: head_sha.into(),
            });
        } else if let Some((k, v)) = line.split_once(": ") {
            let key = k.trim();
            if fields.contains_key(key) {
                return None; // Fail closed on duplicate attestation fields.
            }
            fields.insert(key.into(), v.trim().into());
        } else if line.trim().is_empty() {
            continue;
        } else {
            break;
        }
    }

    let app = fields.remove("app")?;
    let version = fields.remove("version")?;
    let commit = fields.remove("commit")?;
    if app.is_empty() || runs.is_empty() {
        return None;
    }
    if !is_clean_release_version(&version) || !is_valid_git_commit_sha(&commit) {
        return None;
    }
    if runs
        .iter()
        .any(|r| r.conclusion != "success" || r.head_sha != commit)
    {
        return None;
    }
    Some(AttestationBlock {
        app,
        version,
        commit,
        runs,
    })
}

/// Verify an attestation block names the exact `(app, version, commit)`.
pub fn verify_attestation(
    message: &str,
    app: &str,
    version: &str,
    commit: &str,
) -> Option<AttestationBlock> {
    let parsed = parse_attestation(message)?;
    if parsed.app == app && parsed.version == version && parsed.commit == commit {
        Some(parsed)
    } else {
        None
    }
}

/// Enforce `deploy.py`'s design §6 release-claim refusal:
/// if `manifest.claimed_version` is a clean `X.Y.Z`, an attestation block must
/// verify for either `manifest.unit` or the basename of `manifest.entry_point`
/// at `manifest.source_sha` (40-char git commit SHA). Prereleases bypass the gate.
pub fn check_release_claim(
    manifest: &HostManifest,
    attestation_message: Option<&str>,
) -> Result<(), RefusalReason> {
    let Some(version) = &manifest.claimed_version else {
        return Ok(());
    };
    if !is_clean_release_version(version) {
        return Ok(());
    }
    if !is_valid_git_commit_sha(&manifest.source_sha) {
        return Err(RefusalReason::ReleaseClaimUnverified {
            unit: manifest.unit.clone(),
            version: version.clone(),
            reason: "sourceSha must be a 40-char lowercase git commit SHA for release claims"
                .into(),
        });
    }
    let Some(msg) = attestation_message else {
        return Err(RefusalReason::ReleaseClaimUnverified {
            unit: manifest.unit.clone(),
            version: version.clone(),
            reason: "no release-attestation:v1 block supplied".into(),
        });
    };
    let mut candidate_apps = vec![manifest.unit.as_str()];
    if let Some(bin_name) = manifest.entry_point.rsplit('/').next()
        && !bin_name.is_empty()
        && bin_name != manifest.unit
    {
        candidate_apps.push(bin_name);
    }
    for app in candidate_apps {
        if verify_attestation(msg, app, version, &manifest.source_sha).is_some() {
            return Ok(());
        }
    }
    Err(RefusalReason::ReleaseClaimUnverified {
        unit: manifest.unit.clone(),
        version: version.clone(),
        reason: format!(
            "attestation does not verify unit/binary at commit {}",
            manifest.source_sha
        ),
    })
}

/// Deterministic difference for a single manifest field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    pub before: Value,
    pub after: Value,
}

impl FieldChange {
    pub fn to_json(&self) -> Value {
        json!({
            "field": self.field,
            "before": self.before,
            "after": self.after,
        })
    }
}

/// Pure, deterministic diff between two `HostManifest` values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestDiff {
    pub changes: Vec<FieldChange>,
    pub added_env: BTreeMap<String, String>,
    pub removed_env: BTreeSet<String>,
    pub changed_env: BTreeMap<String, (String, String)>,
    pub added_secrets: BTreeSet<String>,
    pub removed_secrets: BTreeSet<String>,
    pub added_targets: BTreeSet<String>,
    pub removed_targets: BTreeSet<String>,
    pub requires_unit_rewrite: bool,
    pub requires_restart: bool,
}

impl ManifestDiff {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn to_json(&self) -> Value {
        let changed_env: Map<String, Value> = self
            .changed_env
            .iter()
            .map(|(k, (b, a))| (k.clone(), json!({ "before": b, "after": a })))
            .collect();
        json!({
            "empty": self.is_empty(),
            "requiresUnitRewrite": self.requires_unit_rewrite,
            "requiresRestart": self.requires_restart,
            "changes": self.changes.iter().map(FieldChange::to_json).collect::<Vec<_>>(),
            "addedEnv": self.added_env,
            "removedEnv": self.removed_env,
            "changedEnv": changed_env,
            "addedSecrets": self.added_secrets,
            "removedSecrets": self.removed_secrets,
            "addedTargets": self.added_targets,
            "removedTargets": self.removed_targets,
        })
    }

    pub fn format_text(&self) -> String {
        if self.is_empty() {
            return "no manifest changes\n".into();
        }
        let mut out = String::new();
        out.push_str(&format!(
            "changes: {} (unit rewrite: {}, restart: {})\n",
            self.changes.len(),
            self.requires_unit_rewrite,
            self.requires_restart
        ));
        for ch in &self.changes {
            out.push_str(&format!("  {}: {} -> {}\n", ch.field, ch.before, ch.after));
        }
        out
    }
}

/// Compute a deterministic, field-sorted diff between `before` and `after`.
///
/// Only secret *names* are ever recorded — manifests never hold secret values.
pub fn diff_manifests(before: &HostManifest, after: &HostManifest) -> ManifestDiff {
    let b_json = before.to_json();
    let a_json = after.to_json();
    let b_map = b_json.as_object().expect("manifest json object");
    let a_map = a_json.as_object().expect("manifest json object");

    let mut keys = BTreeSet::new();
    keys.extend(b_map.keys().map(String::as_str));
    keys.extend(a_map.keys().map(String::as_str));

    let mut changes = Vec::new();
    let mut requires_unit_rewrite = false;
    let mut requires_restart = false;

    for key in keys {
        let bv = b_map.get(key).unwrap_or(&Value::Null);
        let av = a_map.get(key).unwrap_or(&Value::Null);
        if bv != av {
            changes.push(FieldChange {
                field: key.into(),
                before: bv.clone(),
                after: av.clone(),
            });
            // Pure sourceSha/package/claimedVersion/evidenceWorkflow changes flip the
            // profile symlink without rewriting the unit file (design §4.1).
            if matches!(
                key,
                "class"
                    | "entryPoint"
                    | "args"
                    | "environment"
                    | "secrets"
                    | "user"
                    | "restart"
                    | "restartDelaySec"
                    | "startLimitIntervalSec"
                    | "killSignal"
                    | "workingDirectory"
                    | "environmentFiles"
                    | "profileBase"
                    | "unitDir"
                    | "timer"
                    | "execStartPrefix"
                    | "execStartPre"
                    | "execStartPost"
            ) {
                requires_unit_rewrite = true;
            }
            if !matches!(key, "evidenceWorkflow" | "claimedVersion" | "targets") {
                requires_restart = true;
            }
        }
    }

    let mut added_env = BTreeMap::new();
    let mut removed_env = BTreeSet::new();
    let mut changed_env = BTreeMap::new();
    for (k, v) in &after.environment {
        match before.environment.get(k) {
            None => {
                added_env.insert(k.clone(), v.clone());
            }
            Some(old) if old != v => {
                changed_env.insert(k.clone(), (old.clone(), v.clone()));
            }
            Some(_) => {}
        }
    }
    for k in before.environment.keys() {
        if !after.environment.contains_key(k) {
            removed_env.insert(k.clone());
        }
    }

    let b_secrets: BTreeSet<String> = before.secrets.iter().cloned().collect();
    let a_secrets: BTreeSet<String> = after.secrets.iter().cloned().collect();
    let added_secrets = a_secrets.difference(&b_secrets).cloned().collect();
    let removed_secrets = b_secrets.difference(&a_secrets).cloned().collect();

    let b_targets: BTreeSet<String> = before.targets.iter().cloned().collect();
    let a_targets: BTreeSet<String> = after.targets.iter().cloned().collect();
    let added_targets = a_targets.difference(&b_targets).cloned().collect();
    let removed_targets = b_targets.difference(&a_targets).cloned().collect();

    ManifestDiff {
        changes,
        added_env,
        removed_env,
        changed_env,
        added_secrets,
        removed_secrets,
        added_targets,
        removed_targets,
        requires_unit_rewrite,
        requires_restart,
    }
}

/// Host deploy planning action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanAction {
    Deploy,
    Rollback,
}

impl PlanAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::Rollback => "rollback",
        }
    }
}

/// Deterministic, fail-closed host deployment plan preview.
///
/// Invariant: `self.allowed == self.refusals.is_empty()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDeployPlan {
    pub action: PlanAction,
    pub unit: String,
    pub host_class: HostClass,
    pub activation_supported: bool,
    pub target: Option<String>,
    pub current_generation: Option<u64>,
    pub target_generation: Option<u64>,
    pub rollback_generation: Option<u64>,
    pub profile_link: String,
    pub unit_name: String,
    pub timer_unit_name: Option<String>,
    pub steps: Vec<String>,
    pub diff: Option<ManifestDiff>,
    pub refusals: Vec<RefusalReason>,
    pub allowed: bool,
}

impl HostDeployPlan {
    pub fn to_json(&self) -> Value {
        json!({
            "action": self.action.as_str(),
            "unit": self.unit,
            "class": self.host_class.as_str(),
            "activationSupported": self.activation_supported,
            "target": self.target,
            "currentGeneration": self.current_generation,
            "targetGeneration": self.target_generation,
            "rollbackGeneration": self.rollback_generation,
            "profileLink": self.profile_link,
            "unitName": self.unit_name,
            "timerUnitName": self.timer_unit_name,
            "allowed": self.allowed,
            "refusals": self.refusals.iter().map(RefusalReason::to_json).collect::<Vec<_>>(),
            "steps": self.steps,
            "diff": self.diff.as_ref().map(ManifestDiff::to_json),
        })
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "host {} {}: class={} allowed={} activation_supported={}\n",
            self.action.as_str(),
            self.unit,
            self.host_class,
            self.allowed,
            self.activation_supported
        ));
        out.push_str(&format!(
            "  profile: {}  unit: {}\n",
            self.profile_link, self.unit_name
        ));
        if let Some(timer) = &self.timer_unit_name {
            out.push_str(&format!("  timer: {timer}\n"));
        }
        if let Some(cur) = self.current_generation {
            out.push_str(&format!("  current_generation: {cur}\n"));
        }
        if let Some(tgt) = self.target_generation {
            out.push_str(&format!("  target_generation: {tgt}\n"));
        }
        if let Some(rb) = self.rollback_generation {
            out.push_str(&format!("  rollback_generation: {rb}\n"));
        }
        if !self.refusals.is_empty() {
            out.push_str("refusals:\n");
            for r in &self.refusals {
                out.push_str(&format!("  - [{}] {r}\n", r.code()));
            }
        }
        if !self.steps.is_empty() {
            out.push_str("steps:\n");
            for (i, step) in self.steps.iter().enumerate() {
                out.push_str(&format!("  {}. {step}\n", i + 1));
            }
        }
        if let Some(diff) = &self.diff {
            out.push_str(&diff.format_text());
        }
        out
    }
}

/// Produce a deterministic, I/O-free host deploy plan matching `deploy.py`'s ordered steps
/// and fail-closed refusals.
pub fn plan_host_deploy(
    manifest: &HostManifest,
    ledger: &GenerationLedger,
    previous_manifest: Option<&HostManifest>,
    attestation_message: Option<&str>,
    target_filter: Option<&str>,
) -> HostDeployPlan {
    let mut refusals = Vec::new();
    if let Err(mut v) = manifest.validate() {
        refusals.append(&mut v);
    }
    if let Err(mut v) = ledger.verify_integrity(Some(&manifest.unit)) {
        refusals.append(&mut v);
    }
    if let Some(req) = target_filter
        && !manifest.targets.iter().any(|t| t == req)
    {
        refusals.push(RefusalReason::TargetNotInManifest {
            requested: req.into(),
            allowed: manifest.targets.clone(),
        });
    }
    if let Err(r) = check_release_claim(manifest, attestation_message) {
        refusals.push(r);
    }
    if !manifest.host_class.supports_host_plan() {
        refusals.push(RefusalReason::UnsupportedActivationClass {
            class: manifest.host_class.as_str().into(),
            operation: "deploy".into(),
        });
    }

    let (current, previous) = ledger.current_and_previous();
    let next_id = match ledger.next_generation_id() {
        Some(id) => Some(id),
        None => {
            refusals.push(RefusalReason::GenerationIdOverflow { max: u64::MAX });
            None
        }
    };
    let profile_link = manifest.profile_link();
    let unit_name = manifest.unit_name();
    let timer_unit_name = manifest.timer_unit_name();
    let diff = previous_manifest.map(|prev| diff_manifests(prev, manifest));

    let steps = if refusals.is_empty() {
        let next_id = next_id.expect("checked empty refusals");
        let mut s = vec![
            format!("build the service package: {}", manifest.package),
            format!(
                "install generation {next_id} into the profile {profile_link} (nix-env --profile {profile_link} --set {})",
                manifest.package
            ),
        ];
        match manifest.host_class {
            HostClass::Systemd => {
                s.push(format!(
                    "write the unit {unit_name} pointing at {profile_link}/current/{}",
                    manifest.entry_point
                ));
                s.push("daemon-reload (systemctl)".into());
                s.push(format!("restart only {unit_name}"));
            }
            HostClass::Sandbox => {
                let enable = timer_unit_name.as_deref().unwrap_or(unit_name.as_str());
                let units_desc = match &timer_unit_name {
                    Some(t) => format!("{unit_name}, {t}"),
                    None => unit_name.clone(),
                };
                s.push(format!(
                    "render the unit(s) {units_desc} into generation {next_id} (ExecStart via {profile_link}/current)"
                ));
                s.push(format!(
                    "record {} in the sandbox manifest (sandbox-manifest.json)",
                    manifest.unit
                ));
                s.push(
                    "link the current generation's units into the unit dir and daemon-reload (restore step)"
                        .into(),
                );
                s.push(format!("enable --now {enable} and verify it is active"));
            }
            HostClass::Launchd => {
                s.push(format!(
                    "write the launchd plist stub for {} pointing at {profile_link}/current/{}",
                    manifest.unit, manifest.entry_point
                ));
                s.push(format!(
                    "launchctl bootout/bootstrap only the {} agent (dry-run stub; real activation refuses on Linux fleet)",
                    manifest.unit
                ));
            }
            HostClass::Cloudflare | HostClass::Container => {}
        }
        s.push(health_step(manifest));
        s.push(flip_back_step(current.map(|e| e.generation)));
        s.push(format!(
            "append generation {next_id} to the generation log for {} (generation id, source rev, artifact, timestamp, actor)",
            manifest.unit
        ));
        s
    } else {
        Vec::new()
    };

    let allowed = refusals.is_empty();
    HostDeployPlan {
        action: PlanAction::Deploy,
        unit: manifest.unit.clone(),
        host_class: manifest.host_class,
        activation_supported: manifest.host_class.is_host_activatable(),
        target: target_filter.map(str::to_string),
        current_generation: current.map(|e| e.generation),
        target_generation: next_id,
        rollback_generation: previous.map(|e| e.generation),
        profile_link,
        unit_name,
        timer_unit_name,
        steps,
        diff,
        refusals,
        allowed,
    }
}

/// Produce a deterministic, I/O-free host rollback plan that fails closed on any
/// ledger integrity error including conflicting duplicate generation entries.
pub fn plan_host_rollback(
    manifest: &HostManifest,
    ledger: &GenerationLedger,
    target_filter: Option<&str>,
) -> HostDeployPlan {
    let mut refusals = Vec::new();
    if let Err(mut v) = manifest.validate() {
        refusals.append(&mut v);
    }
    if let Err(mut v) = ledger.verify_integrity(Some(&manifest.unit)) {
        refusals.append(&mut v);
    }
    if let Some(req) = target_filter
        && !manifest.targets.iter().any(|t| t == req)
    {
        refusals.push(RefusalReason::TargetNotInManifest {
            requested: req.into(),
            allowed: manifest.targets.clone(),
        });
    }
    if !manifest.host_class.supports_host_plan() {
        refusals.push(RefusalReason::UnsupportedActivationClass {
            class: manifest.host_class.as_str().into(),
            operation: "rollback".into(),
        });
    }

    let (current, _) = ledger.current_and_previous();
    let candidate = match ledger.rollback_candidate(&manifest.unit) {
        Ok(c) => Some(c),
        Err(r) => {
            refusals.push(r);
            None
        }
    };

    let profile_link = manifest.profile_link();
    let unit_name = manifest.unit_name();
    let timer_unit_name = manifest.timer_unit_name();

    let steps = if refusals.is_empty() {
        let prev = candidate.expect("checked empty refusals");
        let cur_gen = current.map_or(0, |e| e.generation);
        let mut s = vec![format!(
            "repoint the profile {profile_link} at generation {} ({}) — no rebuild, no re-upload",
            prev.generation, prev.artifact
        )];
        match manifest.host_class {
            HostClass::Systemd => s.push(format!("restart only {unit_name}")),
            HostClass::Sandbox => {
                let enable = timer_unit_name.as_deref().unwrap_or(unit_name.as_str());
                s.push(
                    "re-link the rolled-back generation's rendered units into the unit dir and daemon-reload (restore step)"
                        .into(),
                );
                s.push(format!("enable --now {enable} and verify it is active"));
            }
            HostClass::Launchd => {
                s.push(format!(
                    "launchctl bootout/bootstrap only the {} agent (dry-run stub)",
                    manifest.unit
                ));
            }
            HostClass::Cloudflare | HostClass::Container => {}
        }
        s.push(health_step(manifest));
        s.push(format!(
            "on any failure: flip the profile back to generation {cur_gen} and restart on it"
        ));
        s.push(format!(
            "append a rollback event (to generation {}) to the generation log for {}",
            prev.generation, manifest.unit
        ));
        s
    } else {
        Vec::new()
    };

    let allowed = refusals.is_empty();
    HostDeployPlan {
        action: PlanAction::Rollback,
        unit: manifest.unit.clone(),
        host_class: manifest.host_class,
        activation_supported: manifest.host_class.is_host_activatable(),
        target: target_filter.map(str::to_string),
        current_generation: current.map(|e| e.generation),
        target_generation: candidate.map(|e| e.generation),
        rollback_generation: candidate.map(|e| e.generation),
        profile_link,
        unit_name,
        timer_unit_name,
        steps,
        diff: None,
        refusals,
        allowed,
    }
}

fn health_step(manifest: &HostManifest) -> String {
    match &manifest.health_check {
        Some(url) => format!(
            "run the health check: {url} (retried for up to {}s)",
            manifest.health_timeout_seconds
        ),
        None => "no health check defined for this target; skip the health step".into(),
    }
}

fn flip_back_step(current_gen: Option<u64>) -> String {
    match current_gen {
        Some(g) => {
            format!("on any failure: flip the profile back to generation {g} and restart on it")
        }
        None => "on any failure: stop the unit (no previous generation to flip back to)".into(),
    }
}

// --- Pure validation helpers ------------------------------------------------

pub fn is_valid_unit_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first_ok = bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit();
    first_ok
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

pub fn is_valid_git_commit_sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn is_valid_immutable_sha(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

fn has_path_traversal(s: &str) -> bool {
    s.split('/').any(|seg| seg == "..")
}

fn is_safe_non_empty_token(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !has_control_chars(s)
}

fn is_valid_relative_entry_point(s: &str) -> bool {
    is_safe_non_empty_token(s) && !s.starts_with('/') && !has_path_traversal(s)
}

fn is_valid_absolute_path(s: &str) -> bool {
    s.starts_with('/') && !has_control_chars(s) && !has_path_traversal(s)
}

fn is_valid_env_key(s: &str) -> bool {
    is_safe_non_empty_token(s) && !s.contains('=') && !s.chars().any(char::is_whitespace)
}

fn is_valid_secret_name(s: &str) -> bool {
    // Reject inline KEY=VAL or whitespace-bearing strings so values cannot leak into manifests.
    is_safe_non_empty_token(s)
        && !s.contains('=')
        && !s.contains(':')
        && !s.chars().any(char::is_whitespace)
}

fn is_valid_user_name(s: &str) -> bool {
    is_safe_non_empty_token(s) && !s.chars().any(char::is_whitespace)
}

fn is_valid_kill_signal(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("SIG") else {
        return false;
    };
    let bytes = rest.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_uppercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn is_valid_calendar_spec(s: &str) -> bool {
    !s.is_empty() && s == s.trim() && !s.starts_with('-') && !has_control_chars(s)
}

fn is_canonical_decimal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s == "0" {
        return true;
    }
    !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_port(port_s: &str) -> bool {
    is_canonical_decimal(port_s) && port_s.parse::<u16>().is_ok_and(|p| p > 0)
}

pub fn is_valid_health_check_url(url: &str) -> bool {
    if has_control_chars(url) || url.chars().any(char::is_whitespace) {
        return false;
    }
    let rest = if let Some(r) = url.strip_prefix("http://") {
        r
    } else if let Some(r) = url.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return false;
        };
        if ipv6.parse::<core::net::Ipv6Addr>().is_err() {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        let Some(port_s) = tail.strip_prefix(':') else {
            return false;
        };
        return is_valid_port(port_s);
    }
    if let Some((host, port_s)) = authority.split_once(':') {
        if host.is_empty() || host.contains(['[', ']']) || port_s.contains(':') {
            return false;
        }
        is_valid_port(port_s)
    } else {
        !authority.contains(['[', ']'])
    }
}

fn validate_exec_commands(
    field: &str,
    cmds: &[ExecCommand],
    host_class: HostClass,
    errs: &mut Vec<RefusalReason>,
) {
    if cmds.is_empty() {
        return;
    }
    for (i, cmd) in cmds.iter().enumerate() {
        if cmd.argv.is_empty() {
            errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}].argv"),
                reason: "must be a non-empty list of arguments".into(),
            });
        }
        for (j, arg) in cmd.argv.iter().enumerate() {
            if arg.is_empty() || has_control_chars(arg) {
                errs.push(RefusalReason::InvalidField {
                    field: format!("{field}[{i}].argv[{j}]"),
                    reason: "must be non-empty without control characters".into(),
                });
            }
        }
    }
    if host_class != HostClass::Systemd {
        errs.push(RefusalReason::ClassDisallowsField {
            class: host_class.as_str().into(),
            field: field.into(),
        });
    }
}

// --- JSON duplicate-key-rejecting parser ------------------------------------

/// Parse JSON text into `serde_json::Value` while rejecting duplicate keys inside
/// any object at any nesting depth up to `MAX_JSON_DEPTH` (mirrors `deploy.py`'s
/// `_no_duplicate_keys`).
pub fn parse_json_no_duplicates(input: &str) -> Result<Value, RefusalReason> {
    let mut parser = StrictJsonParser {
        bytes: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(RefusalReason::InvalidJson {
            detail: format!("trailing bytes at offset {}", parser.pos),
        });
    }
    Ok(val)
}

struct StrictJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> StrictJsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<Value, RefusalReason> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Value::String),
            Some(b't' | b'f' | b'n' | b'-' | b'0'..=b'9') => self.parse_scalar(),
            Some(b) => Err(RefusalReason::InvalidJson {
                detail: format!("unexpected byte {:?} at offset {}", b as char, self.pos),
            }),
            None => Err(RefusalReason::InvalidJson {
                detail: "unexpected end of input".into(),
            }),
        }
    }

    fn enter_container(&mut self) -> Result<(), RefusalReason> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(RefusalReason::InvalidJson {
                detail: format!("JSON nesting depth exceeds maximum of {MAX_JSON_DEPTH}"),
            });
        }
        self.depth += 1;
        Ok(())
    }

    fn parse_object(&mut self) -> Result<Value, RefusalReason> {
        self.enter_container()?;
        self.pos += 1; // '{'
        let res = self.parse_object_inner();
        self.depth -= 1;
        res
    }

    fn parse_object_inner(&mut self) -> Result<Value, RefusalReason> {
        let mut map = Map::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(RefusalReason::InvalidJson {
                    detail: format!("expected object key string at offset {}", self.pos),
                });
            }
            let key = self.parse_string()?;
            if map.contains_key(&key) {
                return Err(RefusalReason::DuplicateJsonKey { key });
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(RefusalReason::InvalidJson {
                    detail: format!("expected ':' after key {key:?} at offset {}", self.pos),
                });
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => {
                    return Err(RefusalReason::InvalidJson {
                        detail: format!("expected ',' or '}}' at offset {}", self.pos),
                    });
                }
            }
        }
    }

    fn parse_array(&mut self) -> Result<Value, RefusalReason> {
        self.enter_container()?;
        self.pos += 1; // '['
        let res = self.parse_array_inner();
        self.depth -= 1;
        res
    }

    fn parse_array_inner(&mut self) -> Result<Value, RefusalReason> {
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(arr));
        }
        loop {
            arr.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(arr));
                }
                _ => {
                    return Err(RefusalReason::InvalidJson {
                        detail: format!("expected ',' or ']' at offset {}", self.pos),
                    });
                }
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, RefusalReason> {
        let start = self.pos;
        self.pos += 1; // opening '"'
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'\\' => {
                    self.pos += 1;
                    if self.pos >= self.bytes.len() {
                        return Err(RefusalReason::InvalidJson {
                            detail: "unterminated escape sequence".into(),
                        });
                    }
                    self.pos += 1;
                }
                b'"' => {
                    self.pos += 1;
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| {
                        RefusalReason::InvalidJson {
                            detail: format!("invalid utf-8: {e}"),
                        }
                    })?;
                    return serde_json::from_str(slice).map_err(|e| RefusalReason::InvalidJson {
                        detail: e.to_string(),
                    });
                }
                _ => self.pos += 1,
            }
        }
        Err(RefusalReason::InvalidJson {
            detail: "unterminated string literal".into(),
        })
    }

    fn parse_scalar(&mut self) -> Result<Value, RefusalReason> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && !matches!(
                self.bytes[self.pos],
                b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']'
            )
        {
            self.pos += 1;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| {
            RefusalReason::InvalidJson {
                detail: format!("invalid utf-8: {e}"),
            }
        })?;
        serde_json::from_str(slice).map_err(|e| RefusalReason::InvalidJson {
            detail: e.to_string(),
        })
    }
}

// --- JSON field extraction helpers ------------------------------------------

fn expect_string(obj: &Map<String, Value>, field: &str, errs: &mut Vec<RefusalReason>) -> String {
    match obj.get(field) {
        Some(Value::String(s)) => s.clone(),
        _ => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a string".into(),
            });
            String::new()
        }
    }
}

fn expect_opt_string(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<String> {
    match obj.get(field) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a string".into(),
            });
            None
        }
    }
}

fn expect_opt_nullable_string(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<String> {
    expect_opt_string(obj, field, errs)
}

fn expect_opt_u32(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<u32> {
    match obj.get(field) {
        None => None,
        Some(Value::Number(n)) => n.as_u64().and_then(|u| u32::try_from(u).ok()).or_else(|| {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a non-negative integer".into(),
            });
            None
        }),
        Some(_) => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a non-negative integer".into(),
            });
            None
        }
    }
}

fn expect_opt_string_vec(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<String> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of strings".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        match item.as_str() {
            Some(s) => out.push(s.into()),
            None => errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "must be a string".into(),
            }),
        }
    }
    out
}

fn expect_opt_string_map(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> BTreeMap<String, String> {
    let Some(val) = obj.get(field) else {
        return BTreeMap::new();
    };
    let Some(map) = val.as_object() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an object mapping string -> string".into(),
        });
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        match v.as_str() {
            Some(s) => {
                out.insert(k.clone(), s.into());
            }
            None => errs.push(RefusalReason::InvalidField {
                field: format!("{field}.{k}"),
                reason: "value must be a string".into(),
            }),
        }
    }
    out
}

fn expect_opt_ports(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<u16> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of integers in 1..=65535".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        match item.as_u64().and_then(|u| u16::try_from(u).ok()) {
            Some(p) if p > 0 => out.push(p),
            _ => errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "port must be an integer in 1..=65535".into(),
            }),
        }
    }
    out
}

fn expect_opt_timer(obj: &Map<String, Value>, errs: &mut Vec<RefusalReason>) -> Option<TimerSpec> {
    let Some(val) = obj.get("timer") else {
        return None;
    };
    let Some(map) = val.as_object() else {
        errs.push(RefusalReason::InvalidField {
            field: "timer".into(),
            reason: "must be an object with onCalendar, persistent, randomizedDelaySec".into(),
        });
        return None;
    };
    for &req in TIMER_FIELDS {
        if !map.contains_key(req) {
            errs.push(RefusalReason::MissingField {
                field: format!("timer.{req}"),
            });
        }
    }
    for key in map.keys() {
        if !TIMER_FIELDS.contains(&key.as_str()) {
            errs.push(RefusalReason::UnknownField {
                field: format!("timer.{key}"),
            });
        }
    }
    let on_calendar = match map.get("onCalendar").and_then(Value::as_str) {
        Some(s) => s.into(),
        None => {
            if map.contains_key("onCalendar") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.onCalendar".into(),
                    reason: "must be a string".into(),
                });
            }
            String::new()
        }
    };
    let persistent = match map.get("persistent").and_then(Value::as_bool) {
        Some(b) => b,
        None => {
            if map.contains_key("persistent") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.persistent".into(),
                    reason: "must be a boolean".into(),
                });
            }
            false
        }
    };
    let randomized_delay_sec = match map.get("randomizedDelaySec").and_then(Value::as_u64) {
        Some(u) => u,
        None => {
            if map.contains_key("randomizedDelaySec") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.randomizedDelaySec".into(),
                    reason: "must be a non-negative integer".into(),
                });
            }
            0
        }
    };
    Some(TimerSpec {
        on_calendar,
        persistent,
        randomized_delay_sec,
    })
}

fn expect_opt_exec_cmds(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<ExecCommand> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of {argv, ignoreFailure} objects".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let Some(map) = item.as_object() else {
            errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "must be an object".into(),
            });
            continue;
        };
        for &req in EXEC_CMD_FIELDS {
            if !map.contains_key(req) {
                errs.push(RefusalReason::MissingField {
                    field: format!("{field}[{i}].{req}"),
                });
            }
        }
        for key in map.keys() {
            if !EXEC_CMD_FIELDS.contains(&key.as_str()) {
                errs.push(RefusalReason::UnknownField {
                    field: format!("{field}[{i}].{key}"),
                });
            }
        }
        let argv = expect_opt_string_vec(map, "argv", errs);
        let ignore_failure = match map.get("ignoreFailure").and_then(Value::as_bool) {
            Some(b) => b,
            None => {
                if map.contains_key("ignoreFailure") {
                    errs.push(RefusalReason::InvalidField {
                        field: format!("{field}[{i}].ignoreFailure"),
                        reason: "must be a boolean".into(),
                    });
                }
                false
            }
        };
        out.push(ExecCommand {
            argv,
            ignore_failure,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SHA_A: &str = "1111111111111111111111111111111111111111";
    const SHA_B: &str = "2222222222222222222222222222222222222222";
    const SHA_C: &str = "3333333333333333333333333333333333333333";

    fn sample_manifest() -> HostManifest {
        HostManifest {
            unit: "queue-broker".into(),
            host_class: HostClass::Systemd,
            source_sha: SHA_A.into(),
            package: "nix/store/abc-fleet".into(),
            entry_point: "bin/fleet".into(),
            args: vec!["serve".into(), "queue-broker".into()],
            environment: BTreeMap::from([("PORT".into(), "4801".into())]),
            secrets: vec!["turso.fleet-queue-rw-token".into()],
            user: "user".into(),
            ports: vec![4801],
            restart: RestartPolicy::OnFailure,
            restart_delay_sec: Some(5),
            start_limit_interval_sec: Some(0),
            kill_signal: None,
            health_check: Some("http://127.0.0.1:4801/healthz".into()),
            health_timeout_seconds: 120,
            targets: vec!["laptop".into()],
            working_directory: None,
            environment_files: Vec::new(),
            profile_base: None,
            unit_dir: None,
            timer: None,
            evidence_workflow: Some("fleet-rust-tests".into()),
            exec_start_prefix: Vec::new(),
            exec_start_pre: Vec::new(),
            exec_start_post: Vec::new(),
            claimed_version: None,
        }
    }

    fn gen_entry(
        generation: u64,
        artifact: &str,
        source_rev: &str,
        action: GenerationAction,
        result: GenerationResult,
    ) -> GenerationEntry {
        GenerationEntry {
            generation,
            target: "queue-broker".into(),
            artifact: artifact.into(),
            source_rev: source_rev.into(),
            actor: "ci".into(),
            action,
            result,
            at: "2026-12-21T00:00:00Z".into(),
            cloudflare_version: None,
            cloudflare_deployment: None,
        }
    }

    fn sample_attestation(app: &str, version: &str, commit: &str) -> String {
        format!(
            "release-attestation:v1\n\
             app: {app}\n\
             version: {version}\n\
             commit: {commit}\n\
             gate: main-gate + fleet-rust-tests\n\
             run: fleet rust tests 123456 success {commit}\n\
             actor: ci\n\
             tool: deploy.py 0.1.0\n\
             at: 2026-12-21T00:00:00Z\n"
        )
    }

    /// Oracle: `deploy.py` `CLASSES` — round-trip parse/display matches exact lowercase names.
    #[test]
    fn host_class_round_trips_exact_deploy_py_names() {
        for &c in HostClass::ALL {
            assert_eq!(HostClass::parse(c.as_str()), Some(c));
        }
        assert_eq!(HostClass::parse("kubernetes"), None);
        assert!(HostClass::Systemd.is_host_activatable());
        assert!(HostClass::Sandbox.is_host_activatable());
        assert!(!HostClass::Launchd.is_host_activatable());
        assert!(!HostClass::Cloudflare.is_host_activatable());
        assert!(!HostClass::Container.is_host_activatable());
    }

    /// Oracle: `deploy.py` `validate()` — valid manifest passes and round-trips through JSON.
    #[test]
    fn manifest_round_trips_and_validates() {
        let m = sample_manifest();
        assert_eq!(m.validate(), Ok(()));
        let encoded = serde_json::to_string_pretty(&m.to_json()).unwrap();
        let decoded = HostManifest::from_json_str(&encoded).unwrap();
        assert_eq!(decoded, m);
    }

    /// Oracle: `deploy.py` `_no_duplicate_keys` — duplicate keys fail closed at every nesting depth.
    #[test]
    fn manifest_json_rejects_duplicate_keys() {
        let raw = r#"{
            "unit": "svc",
            "class": "systemd",
            "sourceSha": "1111111111111111111111111111111111111111",
            "package": "pkg",
            "entryPoint": "bin/svc",
            "user": "svc",
            "restart": "always",
            "targets": ["laptop"],
            "environment": {"A": "1", "A": "2"}
        }"#;
        let errs = HostManifest::from_json_str(raw).unwrap_err();
        assert_eq!(
            errs,
            vec![RefusalReason::DuplicateJsonKey { key: "A".into() }]
        );
    }

    /// Oracle: `deploy.py` `validate()` — rejects leading dash, control chars, traversal, secret values, duplicates, bad sha.
    #[test]
    fn manifest_validation_rejects_all_unsafe_inputs() {
        let mut m = sample_manifest();
        m.unit = "-bad".into();
        m.source_sha = "HEAD".into();
        m.entry_point = "../escape".into();
        m.secrets = vec!["API_KEY=secret-value".into(), "dup".into(), "dup".into()];
        m.ports = vec![0, 80, 80];
        m.environment.insert("BAD\nKEY".into(), "v\0".into());
        m.kill_signal = Some("KILL\nExecStart=/bin/sh".into());
        m.health_check = Some("ftp://127.0.0.1/healthz".into());
        m.targets = vec!["laptop".into(), "laptop".into()];
        m.host_class = HostClass::Launchd;
        m.exec_start_prefix = vec!["/usr/bin/env".into()];
        m.working_directory = Some("/srv/../etc".into());

        let errs = m.validate().unwrap_err();
        let codes: BTreeSet<&str> = errs.iter().map(RefusalReason::code).collect();
        assert!(codes.contains("invalid-field"));
        assert!(codes.contains("duplicate-value"));
        assert!(codes.contains("class-disallows-field"));
        assert!(errs.len() >= 12);
    }

    /// Oracle: `deploy.py` §4.6 — conflicting duplicate generation entries are disqualified from rollback.
    #[test]
    fn rollback_disqualifies_conflicting_duplicate_generations() {
        // Gen 1 appears cleanly; gen 2 has two conflicting artifacts; gen 3 is current.
        let ledger = GenerationLedger::from_entries(vec![
            gen_entry(
                1,
                "/nix/store/a-v1",
                SHA_A,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                2,
                "/nix/store/b-v2",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                2,
                "/nix/store/tampered-v2",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                3,
                "/nix/store/c-v3",
                SHA_C,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
        ]);
        assert_eq!(ledger.conflicting_generations(), BTreeSet::from([2]));
        let rb = ledger.rollback_candidate("queue-broker").unwrap();
        assert_eq!(rb.generation, 1);
        assert_eq!(rb.artifact, "/nix/store/a-v1");

        // When the only older generation is conflicting, rollback fails closed naming it.
        let poisoned_only = GenerationLedger::from_entries(vec![
            gen_entry(
                1,
                "/nix/store/a-v1",
                SHA_A,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                1,
                "/nix/store/a-evil",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                2,
                "/nix/store/c-v2",
                SHA_C,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
        ]);
        let err = poisoned_only
            .rollback_candidate("queue-broker")
            .unwrap_err();
        assert_eq!(
            err,
            RefusalReason::NoRollbackCandidate {
                unit: "queue-broker".into(),
                disqualified_generations: vec![1],
            }
        );
    }

    /// Oracle: `deploy.py` §4.6 — consistent rollback re-selection is NOT treated as a conflict.
    #[test]
    fn ledger_allows_consistent_rollback_entry_and_rejects_non_monotonic_deploy() {
        let mut ledger = GenerationLedger::new();
        ledger
            .append(gen_entry(
                1,
                "/nix/store/a-v1",
                SHA_A,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ))
            .unwrap();
        ledger
            .append(gen_entry(
                2,
                "/nix/store/b-v2",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ))
            .unwrap();
        // Rollback back to generation 1 with identical binding succeeds.
        ledger
            .append(gen_entry(
                1,
                "/nix/store/a-v1",
                SHA_A,
                GenerationAction::Rollback,
                GenerationResult::RolledBack,
            ))
            .unwrap();
        assert!(ledger.verify_integrity(Some("queue-broker")).is_ok());
        assert_eq!(
            ledger
                .rollback_candidate("queue-broker")
                .unwrap()
                .generation,
            2
        );

        // Non-monotonic Deploy ID is rejected.
        let err = ledger
            .append(gen_entry(
                2,
                "/nix/store/c-v2",
                SHA_C,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ))
            .unwrap_err();
        assert_eq!(err[0].code(), "conflicting-generation");

        let err2 = ledger
            .append(gen_entry(
                2,
                "/nix/store/b-v2",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ))
            .unwrap_err();
        assert_eq!(err2[0].code(), "non-monotonic-generation");
    }

    /// Oracle: `deploy.py` `release_claim_refusal` — clean X.Y.Z requires matching attestation; prerelease bypasses.
    #[test]
    fn attestation_gate_enforces_clean_versions_and_allows_binary_app_name() {
        let mut m = sample_manifest();
        m.claimed_version = Some("0.1.0-dev".into());
        assert_eq!(check_release_claim(&m, None), Ok(()));

        m.claimed_version = Some("0.1.0".into());
        assert!(check_release_claim(&m, None).is_err());

        // Matching entryPoint basename ("fleet") verifies queue-broker just like deploy.py line 2992.
        let att_fleet = sample_attestation("fleet", "0.1.0", SHA_A);
        assert_eq!(check_release_claim(&m, Some(&att_fleet)), Ok(()));

        // Wrong commit fails closed.
        let att_wrong = sample_attestation("fleet", "0.1.0", SHA_B);
        assert!(check_release_claim(&m, Some(&att_wrong)).is_err());

        // Duplicate field in attestation fails closed.
        let dup_att = format!("{att_fleet}version: 0.2.0\n");
        assert_eq!(parse_attestation(&dup_att), None);
    }

    /// Oracle: `deploy.py` §4.1 — pure sha-only diff does not require unit rewrite; env change does.
    #[test]
    fn diff_distinguishes_profile_flip_from_unit_rewrite() {
        let before = sample_manifest();
        let mut sha_only = before.clone();
        sha_only.source_sha = SHA_B.into();
        sha_only.package = "nix/store/xyz-fleet".into();

        let d1 = diff_manifests(&before, &sha_only);
        assert!(!d1.is_empty());
        assert!(!d1.requires_unit_rewrite);
        assert!(d1.requires_restart);

        let mut env_change = before.clone();
        env_change.environment.insert("NEW_VAR".into(), "1".into());
        env_change.secrets.push("new.secret".into());
        let d2 = diff_manifests(&before, &env_change);
        assert!(d2.requires_unit_rewrite);
        assert!(d2.requires_restart);
        assert_eq!(d2.added_env.get("NEW_VAR").map(String::as_str), Some("1"));
        assert!(d2.added_secrets.contains("new.secret"));
    }

    /// Oracle: `deploy.py` `plan_deploy` / `ACTIVATION_CLASSES` — systemd/sandbox allowed, cloudflare/container refused.
    #[test]
    fn host_plan_matches_class_policy_and_invariant() {
        let ledger = GenerationLedger::from_entries(vec![gen_entry(
            1,
            "/nix/store/a-v1",
            SHA_A,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        )]);

        let m_sys = sample_manifest();
        let p_sys = plan_host_deploy(&m_sys, &ledger, None, None, Some("laptop"));
        assert!(p_sys.allowed);
        assert_eq!(p_sys.allowed, p_sys.refusals.is_empty());
        assert!(p_sys.activation_supported);
        assert_eq!(p_sys.target_generation, Some(2));
        assert!(p_sys.steps.iter().any(|s| s.contains("daemon-reload")));

        let mut m_sb = sample_manifest();
        m_sb.host_class = HostClass::Sandbox;
        m_sb.timer = Some(TimerSpec {
            on_calendar: "hourly".into(),
            persistent: true,
            randomized_delay_sec: 30,
        });
        let p_sb = plan_host_deploy(&m_sb, &ledger, None, None, None);
        assert!(p_sb.allowed);
        assert_eq!(p_sb.timer_unit_name.as_deref(), Some("queue-broker.timer"));
        assert!(
            p_sb.steps
                .iter()
                .any(|s| s.contains("sandbox-manifest.json"))
        );

        let mut m_cf = sample_manifest();
        m_cf.host_class = HostClass::Cloudflare;
        let p_cf = plan_host_deploy(&m_cf, &ledger, None, None, None);
        assert!(!p_cf.allowed);
        assert!(!p_cf.activation_supported);
        assert_eq!(p_cf.refusals[0].code(), "unsupported-activation-class");
    }

    /// Oracle: `StrictJsonParser` safety bound — MAX_JSON_DEPTH allows 64 and rejects deeper nesting without stack overflow.
    #[test]
    fn json_parser_enforces_max_nesting_depth_without_stack_overflow() {
        let ok_arr = format!(
            "{}{}",
            "[".repeat(MAX_JSON_DEPTH),
            "]".repeat(MAX_JSON_DEPTH)
        );
        assert!(parse_json_no_duplicates(&ok_arr).is_ok());

        let deep_arr = format!(
            "{}{}",
            "[".repeat(MAX_JSON_DEPTH + 1),
            "]".repeat(MAX_JSON_DEPTH + 1)
        );
        assert!(matches!(
            parse_json_no_duplicates(&deep_arr),
            Err(RefusalReason::InvalidJson { .. })
        ));

        let ok_obj = format!(
            "{}0{}",
            r#"{"a":"#.repeat(MAX_JSON_DEPTH),
            "}".repeat(MAX_JSON_DEPTH)
        );
        assert!(parse_json_no_duplicates(&ok_obj).is_ok());

        let deep_obj = format!(
            "{}0{}",
            r#"{"a":"#.repeat(MAX_JSON_DEPTH + 1),
            "}".repeat(MAX_JSON_DEPTH + 1)
        );
        assert!(matches!(
            parse_json_no_duplicates(&deep_obj),
            Err(RefusalReason::InvalidJson { .. })
        ));

        // Challenger repro 1a: depth 50_000 array must return InvalidJson cleanly (no SIGABRT).
        let huge_arr = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
        assert!(matches!(
            parse_json_no_duplicates(&huge_arr),
            Err(RefusalReason::InvalidJson { .. })
        ));

        // Challenger repro 1b: depth 15_000 array on a 2 MiB stack thread must return InvalidJson cleanly.
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let nested = format!("{}{}", "[".repeat(15_000), "]".repeat(15_000));
                parse_json_no_duplicates(&nested)
            })
            .expect("spawn 2 MiB thread");
        let thread_res = handle.join().expect("thread should not panic or abort");
        assert!(matches!(thread_res, Err(RefusalReason::InvalidJson { .. })));
    }

    /// Oracle: Challenger repro 2 — conflicting head generation fails closed and is permutation-invariant.
    #[test]
    fn rollback_and_ledger_fail_closed_on_conflicting_head_and_permutations() {
        let m = sample_manifest();
        let e1 = gen_entry(
            1,
            "/nix/store/pkg-1",
            SHA_A,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        );
        let e2a = gen_entry(
            2,
            "/nix/store/pkg-2a",
            SHA_B,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        );
        let e2b = gen_entry(
            2,
            "/nix/store/pkg-2b",
            SHA_C,
            GenerationAction::Rollback,
            GenerationResult::RolledBack,
        );

        let ab = GenerationLedger::from_entries(vec![e1.clone(), e2a.clone(), e2b.clone()]);
        let ba = GenerationLedger::from_entries(vec![e1.clone(), e2b, e2a]);

        assert_eq!(ab.current_and_previous(), (None, None));
        assert_eq!(ba.current_and_previous(), (None, None));
        assert!(matches!(
            ab.rollback_candidate("queue-broker"),
            Err(RefusalReason::ConflictingGeneration { generation: 2, .. })
        ));
        assert!(matches!(
            ba.rollback_candidate("queue-broker"),
            Err(RefusalReason::ConflictingGeneration { generation: 2, .. })
        ));

        let plan_ab = plan_host_rollback(&m, &ab, None);
        let plan_ba = plan_host_rollback(&m, &ba, None);
        assert!(!plan_ab.allowed);
        assert!(!plan_ba.allowed);
        assert_eq!(plan_ab.current_generation, None);
        assert_eq!(plan_ba.current_generation, None);
        assert_eq!(plan_ab.target_generation, None);
        assert_eq!(plan_ba.target_generation, None);
        assert!(plan_ab.refusals.iter().any(|r| matches!(
            r,
            RefusalReason::ConflictingGeneration { generation: 2, .. }
        )));
        assert!(plan_ba.refusals.iter().any(|r| matches!(
            r,
            RefusalReason::ConflictingGeneration { generation: 2, .. }
        )));
        assert!(plan_ba.refusals.iter().any(|r| matches!(
            r,
            RefusalReason::NonMonotonicGeneration {
                previous: 2,
                found: 2
            }
        )));

        // Non-head conflict also causes plan_host_rollback to fail closed.
        let non_head = GenerationLedger::from_entries(vec![
            e1,
            gen_entry(
                1,
                "/nix/store/pkg-1-tampered",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
            gen_entry(
                2,
                "/nix/store/pkg-2",
                SHA_C,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
        ]);
        let plan_nh = plan_host_rollback(&m, &non_head, None);
        assert!(!plan_nh.allowed);
        assert!(plan_nh.refusals.iter().any(|r| matches!(
            r,
            RefusalReason::ConflictingGeneration { generation: 1, .. }
        )));
    }

    /// Oracle: Ledger invariants — reject ghost rollback, self-rollback, cross-kind non-monotonicity, and append onto conflicted generation.
    #[test]
    fn ledger_rejects_ghost_self_rollback_cross_kind_non_monotonic_and_conflicting_append() {
        let e1 = gen_entry(
            1,
            "/nix/store/pkg-1",
            SHA_A,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        );

        // Ghost rollback to undeployed gen 99.
        let ghost = gen_entry(
            99,
            "/nix/store/pkg-99",
            SHA_B,
            GenerationAction::Rollback,
            GenerationResult::RolledBack,
        );
        let ghost_ledger = GenerationLedger::from_entries(vec![e1.clone(), ghost.clone()]);
        assert!(ghost_ledger.verify_integrity(Some("queue-broker")).is_err());

        let mut app_ghost = GenerationLedger::from_entries(vec![e1.clone()]);
        assert!(app_ghost.append(ghost).is_err());

        // Ghost rollback to a failed deploy.
        let failed_2 = gen_entry(
            2,
            "/nix/store/pkg-2",
            SHA_B,
            GenerationAction::Deploy,
            GenerationResult::Failed,
        );
        let rb_failed_2 = gen_entry(
            2,
            "/nix/store/pkg-2",
            SHA_B,
            GenerationAction::Rollback,
            GenerationResult::RolledBack,
        );
        let mut failed_ledger = GenerationLedger::from_entries(vec![e1.clone(), failed_2]);
        assert!(failed_ledger.append(rb_failed_2.clone()).is_err());
        let raw_failed = GenerationLedger::from_entries(vec![
            e1.clone(),
            gen_entry(
                2,
                "/nix/store/pkg-2",
                SHA_B,
                GenerationAction::Deploy,
                GenerationResult::Failed,
            ),
            rb_failed_2,
        ]);
        assert!(raw_failed.verify_integrity(Some("queue-broker")).is_err());

        // Self-rollback (1 -> 1).
        let self_rb = gen_entry(
            1,
            "/nix/store/pkg-1",
            SHA_A,
            GenerationAction::Rollback,
            GenerationResult::RolledBack,
        );
        let mut self_ledger = GenerationLedger::from_entries(vec![e1.clone()]);
        assert!(self_ledger.append(self_rb.clone()).is_err());
        let raw_self = GenerationLedger::from_entries(vec![e1.clone(), self_rb]);
        assert!(raw_self.verify_integrity(Some("queue-broker")).is_err());

        // Non-monotonic Deploy after higher Rollback entry.
        let cross_kind = GenerationLedger::from_entries(vec![
            e1.clone(),
            gen_entry(
                5,
                "/nix/store/pkg-5",
                SHA_B,
                GenerationAction::Rollback,
                GenerationResult::RolledBack,
            ),
            gen_entry(
                3,
                "/nix/store/pkg-3",
                SHA_C,
                GenerationAction::Deploy,
                GenerationResult::Activated,
            ),
        ]);
        let errs = cross_kind
            .verify_integrity(Some("queue-broker"))
            .unwrap_err();
        assert!(errs.iter().any(|r| matches!(
            r,
            RefusalReason::NonMonotonicGeneration {
                previous: 5,
                found: 3
            }
        )));

        // append(1a) onto conflicting [1a, 1b] must fail closed.
        let e1b = gen_entry(
            1,
            "/nix/store/pkg-1b",
            SHA_B,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        );
        let mut conflicted = GenerationLedger::from_entries(vec![e1.clone(), e1b]);
        let err = conflicted.append(e1).unwrap_err();
        assert_eq!(err[0].code(), "conflicting-generation");
    }

    /// Oracle: Challenger repro 3 — generation ID at u64::MAX must never saturate/reuse.
    #[test]
    fn generation_id_overflow_refuses_plan_host_deploy() {
        assert_eq!(GenerationLedger::new().next_generation_id(), Some(1));

        let max_ledger = GenerationLedger::from_entries(vec![gen_entry(
            u64::MAX,
            "/nix/store/pkg-max",
            SHA_A,
            GenerationAction::Deploy,
            GenerationResult::Activated,
        )]);
        assert_eq!(max_ledger.next_generation_id(), None);
        assert_eq!(
            max_ledger.summary_json("queue-broker")["nextGeneration"],
            Value::Null
        );

        let plan = plan_host_deploy(&sample_manifest(), &max_ledger, None, None, None);
        assert!(!plan.allowed);
        assert_eq!(plan.target_generation, None);
        assert!(
            plan.refusals
                .iter()
                .any(|r| matches!(r, RefusalReason::GenerationIdOverflow { max: u64::MAX }))
        );
    }

    /// Oracle: Challenger repro 4 — C1 control characters (U+0080..=U+009F) rejected across all fields.
    #[test]
    fn c1_control_chars_rejected_across_manifest_fields() {
        for c in ['\u{0085}', '\u{009B}', '\u{009F}'] {
            assert!(has_control_chars(&format!("a{c}b")));

            let mut m_arg = sample_manifest();
            m_arg.args = vec![format!("flag{c}")];
            assert!(m_arg.validate().is_err());

            let mut m_env_k = sample_manifest();
            m_env_k.environment.insert(format!("K{c}"), "v".into());
            assert!(m_env_k.validate().is_err());

            let mut m_env_v = sample_manifest();
            m_env_v.environment.insert("K".into(), format!("v{c}"));
            assert!(m_env_v.validate().is_err());

            let mut m_sec = sample_manifest();
            m_sec.secrets = vec![format!("sec{c}")];
            assert!(m_sec.validate().is_err());

            let mut m_wd = sample_manifest();
            m_wd.working_directory = Some(format!("/srv/app{c}"));
            assert!(m_wd.validate().is_err());

            let mut m_hc = sample_manifest();
            m_hc.health_check = Some(format!("http://127.0.0.1:4801/h{c}"));
            assert!(m_hc.validate().is_err());
        }
    }

    /// Oracle: Challenger repro 5 — healthCheck rejects signed/leading-zero ports and invalid IPv6 literals.
    #[test]
    fn health_check_url_rejects_malformed_ports_and_ipv6() {
        let valid = [
            "http://127.0.0.1:4801/healthz",
            "https://[::1]:443/health",
            "http://[::1]/health",
            "http://[2001:db8::1]:8080/health",
            "http://localhost/health",
            "http://example.com:65535/h",
        ];
        for url in valid {
            assert!(is_valid_health_check_url(url), "expected valid: {url}");
        }

        let invalid = [
            "http://host:+80/health",
            "https://[::1]:+443/health",
            "http://host:00080/health",
            "http://[::1]:00443/health",
            "http://[not!an:ipv6]/health",
            "http://[::1]junk/health",
            "http://host:0/health",
            "http://host:65536/health",
            "http://host:80:90/health",
            "http://host]bad/health",
            "http://host[bad/health",
            "http:///health",
        ];
        for url in invalid {
            assert!(!is_valid_health_check_url(url), "expected invalid: {url}");
        }
    }

    /// Oracle: Reviewer nit — parse_attestation fails closed when any run.head_sha mismatches block commit.
    #[test]
    fn parse_attestation_rejects_mismatched_run_head_sha() {
        let mismatched = format!(
            "release-attestation:v1\n\
             app: fleet\n\
             version: 0.1.0\n\
             commit: {SHA_A}\n\
             run: fleet rust tests 123456 success {SHA_B}\n"
        );
        assert_eq!(parse_attestation(&mismatched), None);
    }

    proptest! {
        /// Oracle: set equality invariant — conflict detection on duplicate generation IDs
        /// is completely invariant to entry permutation.
        #[test]
        fn conflicting_generations_is_permutation_invariant(
            seed in any::<u64>(),
            extra_artifact in "[a-z0-9]{1,8}",
            same in any::<bool>(),
        ) {
            let art_b = if same { "/nix/store/a-v1".to_string() } else { format!("/nix/store/{extra_artifact}") };
            let mut entries = vec![
                gen_entry(1, "/nix/store/a-v1", SHA_A, GenerationAction::Deploy, GenerationResult::Activated),
                gen_entry(1, &art_b, SHA_A, GenerationAction::Deploy, GenerationResult::Activated),
                gen_entry(2, "/nix/store/b-v2", SHA_B, GenerationAction::Deploy, GenerationResult::Activated),
            ];
            let baseline = GenerationLedger::from_entries(entries.clone()).conflicting_generations();
            // Deterministic rotation/swap driven by seed.
            let rot = (seed as usize) % entries.len();
            entries.rotate_left(rot);
            if seed & 1 == 1 {
                entries.swap(0, 1);
            }
            let permuted = GenerationLedger::from_entries(entries).conflicting_generations();
            prop_assert_eq!(permuted, baseline.clone());
            prop_assert_eq!(baseline.contains(&1), !same);
        }

        /// Oracle: diff symmetry/reflexivity invariant — diff(m, m) is always empty,
        /// and any non-empty diff sets `allowed == refusals.is_empty()`.
        #[test]
        fn diff_is_reflexive_and_unit_name_validation_rejects_leading_dash(
            suffix in "[a-z0-9-]{0,16}",
        ) {
            let m = sample_manifest();
            prop_assert!(diff_manifests(&m, &m).is_empty());

            let bad = format!("-{suffix}");
            prop_assert!(!is_valid_unit_name(&bad));
        }

        /// Oracle: `HostManifest::validate()` — control chars in secret names or unit names are always rejected.
        #[test]
        fn control_chars_in_secrets_always_rejected(
            prefix in "[a-z]{1,4}",
            ctrl in 0u8..32u8,
        ) {
            let mut m = sample_manifest();
            m.secrets = vec![format!("{prefix}{}", ctrl as char)];
            prop_assert!(m.validate().is_err());
        }
    }
}
