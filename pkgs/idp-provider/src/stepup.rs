//! RFC 9470 OAuth 2.0 Step-Up Authentication Challenge Protocol.
//!
//! A resource server (or this provider acting for its sensitive
//! endpoints) that needs stronger or fresher authentication than the
//! presented access token evidences answers `401 Unauthorized` with a
//! `WWW-Authenticate: Bearer` challenge carrying
//! `error="insufficient_user_authentication"` plus the `acr_values`
//! and/or `max_age` parameters the client must satisfy (RFC 9470 §3).
//!
//! Ordering contract (issue #24829): the step-up challenge is issued
//! strictly AFTER policy authorization — a caller that policy denies
//! gets `403`, never a step-up challenge, so the challenge cannot be
//! used to probe policy or to push unauthorized callers into an
//! authentication loop. Clients retry a step-up challenge a bounded
//! number of times; beyond the bound the challenge is final, which
//! prevents step-up loops (RFC 9470 §3: the client MUST NOT loop
//! indefinitely).

/// Maximum number of times a client may answer a step-up challenge
/// for one original request before the loop bound trips.
pub const MAX_STEP_UP_ATTEMPTS: u32 = 3;

/// What a sensitive endpoint requires of the caller's authentication.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepUpRequirement {
    /// Acceptable Authentication Context Class Reference values, in
    /// preference order (RFC 9470 `acr_values`, space-delimited).
    pub acr_values: Vec<String>,
    /// Maximum permitted age, in seconds, of the user's authentication
    /// (RFC 9470 `max_age`, measured against the token's `auth_time`).
    pub max_age: Option<u64>,
}

/// The outcome of evaluating a request against policy + step-up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepUpOutcome {
    /// Policy authorization denied: answer 403; no challenge is issued.
    Forbidden,
    /// Policy allows the caller but authentication is insufficient or
    /// stale: answer 401 with this `WWW-Authenticate` header value.
    Challenge(String),
    /// Policy allows and authentication satisfies the requirement.
    Allow,
}

/// Escape a value for an HTTP quoted-string (RFC 9110 §5.6.4):
/// backslash and double-quote are backslash-escaped.
fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        if ch == '"' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

impl StepUpRequirement {
    /// True when the presented authentication satisfies this
    /// requirement: the token's `acr` claim must be one of the
    /// required values (when any are required), and `auth_time` must
    /// be present and no older than `max_age` (when set). A missing
    /// `auth_time` can never satisfy a freshness requirement
    /// (RFC 9470 §3: `max_age` is evaluated against `auth_time`).
    pub fn is_satisfied(&self, acr: Option<&str>, auth_time: Option<i64>, now: i64) -> bool {
        if !self.acr_values.is_empty() {
            match acr {
                Some(value) if self.acr_values.iter().any(|v| v == value) => {}
                _ => return false,
            }
        }
        if let Some(max_age) = self.max_age {
            match auth_time {
                Some(t) if t <= now && (now - t) <= max_age as i64 => {}
                _ => return false,
            }
        }
        true
    }

    /// The RFC 9470 §3 `WWW-Authenticate` challenge value for this
    /// requirement: `Bearer` scheme, the
    /// `insufficient_user_authentication` error code, then
    /// `acr_values` / `max_age` when the requirement carries them.
    pub fn challenge(&self) -> String {
        let mut out = String::from("Bearer error=");
        out.push_str(&quoted("insufficient_user_authentication"));
        if !self.acr_values.is_empty() {
            out.push_str(", acr_values=");
            out.push_str(&quoted(&self.acr_values.join(" ")));
        }
        if let Some(max_age) = self.max_age {
            out.push_str(", max_age=");
            out.push_str(&quoted(&max_age.to_string()));
        }
        out
    }

    /// Parse the parameters of a Bearer challenge produced by
    /// [`StepUpRequirement::challenge`] (or a conforming peer) back
    /// into a requirement. Returns `None` when the challenge is not a
    /// step-up challenge for the Bearer scheme.
    pub fn parse_challenge(header: &str) -> Option<StepUpRequirement> {
        let rest = header.trim().strip_prefix("Bearer ")?;
        let mut req = StepUpRequirement::default();
        let mut saw_error = false;
        for part in split_auth_params(rest) {
            let (name, value) = part.split_once('=')?;
            let value = unquote(value.trim());
            match name.trim() {
                "error" => {
                    if value != "insufficient_user_authentication" {
                        return None;
                    }
                    saw_error = true;
                }
                "acr_values" => {
                    req.acr_values = value
                        .split(' ')
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                "max_age" => {
                    req.max_age = value.parse().ok();
                }
                _ => {}
            }
        }
        if saw_error { Some(req) } else { None }
    }
}

/// Split an auth-param list on commas that are outside quoted-strings.
fn split_auth_params(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' && in_quotes {
            current.push(ch);
            escaped = true;
        } else if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
        } else if ch == ',' && !in_quotes {
            parts.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut escaped = false;
        for ch in inner.chars() {
            if escaped {
                out.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        value.to_owned()
    }
}

/// Evaluate one request: policy first, step-up second (issue #24829's
/// ordering contract). `policy_allowed` is the 403 policy decision;
/// only a policy-allowed caller can receive a step-up challenge.
pub fn evaluate(
    policy_allowed: bool,
    requirement: &StepUpRequirement,
    acr: Option<&str>,
    auth_time: Option<i64>,
    now: i64,
) -> StepUpOutcome {
    if !policy_allowed {
        return StepUpOutcome::Forbidden;
    }
    if requirement.is_satisfied(acr, auth_time, now) {
        StepUpOutcome::Allow
    } else {
        StepUpOutcome::Challenge(requirement.challenge())
    }
}

/// The client-side loop bound: after `attempts` answered challenges
/// for one original request, no further step-up retry is permitted
/// and the last 401 is final.
pub fn retry_allowed(attempts: u32) -> bool {
    attempts < MAX_STEP_UP_ATTEMPTS
}
