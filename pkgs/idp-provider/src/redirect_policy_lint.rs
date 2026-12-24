//! HTTP redirect status-code policy lint (issue #25449).
//!
//! Oracles: RFC 9110 §15.4. 301 and 302 historically allow the
//! client to rewrite a POST into a GET on the redirected
//! request, so a mutating API endpoint that redirects with 301
//! or 302 can silently lose its method and body; 307 and 308
//! guarantee the method and body are preserved (308 is the
//! permanent form of 307). For the browser post/redirect/get
//! pattern the correct code is the opposite shape: 303 See
//! Other deliberately converts the follow-up request to a GET
//! of the result page, so a form submission redirected with
//! 301/302/307/308 either replays the POST or relies on
//! undefined rewriting behaviour.

/// What kind of traffic a redirect rule serves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RedirectKind {
    /// An API endpoint whose requests mutate state.
    MutatingApi,
    /// A browser form submission (post/redirect/get).
    FormPost,
    /// A read-only GET endpoint (method preservation is moot).
    ReadOnlyGet,
}

/// One redirect rule, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedirectRuleSpec {
    pub name: String,
    pub kind: RedirectKind,
    pub status: u16,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RedirectRule {
    /// A mutating API redirects with something other than
    /// 307/308, risking method/body rewriting.
    MutatingRedirectNot307Or308,
    /// A form post/redirect/get redirects with something other
    /// than 303, risking a replayed POST or undefined rewriting.
    FormRedirectNot303,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedirectFinding {
    pub rule: RedirectRule,
    pub detail: String,
}

/// Lint one redirect rule.
#[must_use]
pub fn lint_redirect(r: &RedirectRuleSpec) -> Vec<RedirectFinding> {
    let mut out = Vec::new();
    match r.kind {
        RedirectKind::MutatingApi if r.status != 307 && r.status != 308 => {
            out.push(RedirectFinding {
                rule: RedirectRule::MutatingRedirectNot307Or308,
                detail: format!(
                    "{}: mutating API redirects with {}; only 307/308 preserve method and body",
                    r.name, r.status
                ),
            });
        }
        RedirectKind::FormPost if r.status != 303 => {
            out.push(RedirectFinding {
                rule: RedirectRule::FormRedirectNot303,
                detail: format!(
                    "{}: form submission redirects with {}; post/redirect/get requires 303 See Other",
                    r.name, r.status
                ),
            });
        }
        _ => {}
    }
    out
}

/// Lint a whole routing table.
#[must_use]
pub fn lint_redirects(rs: &[RedirectRuleSpec]) -> Vec<RedirectFinding> {
    rs.iter().flat_map(lint_redirect).collect()
}
