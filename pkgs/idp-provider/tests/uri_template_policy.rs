//! URI Template expansion-level / reserved-operator policy
//! tests (issue #25047).
//! Oracle: RFC 6570 §2.2 (operator table and levels 1–4),
//! §3.2 (expansion per operator, including the worked examples
//! of §1.2 against the §1.2 example variables), and the
//! encoding split that makes reserved expansion unsafe for
//! untrusted values: simple/path expansion percent-encodes the
//! reserved set, reserved/fragment expansion passes it through.

use idp_provider::uri_template_policy::{
    Operator, ParseError, Violation, audit, expand, required_level,
};

#[test]
fn levels_follow_the_rfc6570_ladder() {
    // Level 1: simple expansion, one variable.
    assert_eq!(required_level("{var}").unwrap(), 1);
    assert_eq!(required_level("/users/{id}").unwrap(), 1);
    // Level 2: reserved and fragment operators.
    assert_eq!(required_level("{+var}").unwrap(), 2);
    assert_eq!(required_level("{#var}").unwrap(), 2);
    // Level 3: several variables, and the label / path /
    // path-style / query operators.
    assert_eq!(required_level("{x,y}").unwrap(), 3);
    assert_eq!(required_level("{/x,y}").unwrap(), 3);
    assert_eq!(required_level("{.x,y}").unwrap(), 3);
    assert_eq!(required_level("{;x,y}").unwrap(), 3);
    assert_eq!(required_level("{?x,y}").unwrap(), 3);
    assert_eq!(required_level("{&x}").unwrap(), 3);
    // Level 4: explode and prefix modifiers, any operator.
    assert_eq!(required_level("{var*}").unwrap(), 4);
    assert_eq!(required_level("{var:3}").unwrap(), 4);
    assert_eq!(required_level("{/var*}").unwrap(), 4);
    // A literal-only template relies on no level.
    assert_eq!(required_level("/healthz").unwrap(), 0);
}

#[test]
fn expansion_matches_rfc6570_worked_examples() {
    // RFC 6570 §1.2 example variables, §3.2 expansions.
    let vars = [("var", "value"), ("hello", "Hello World!")];
    assert_eq!(expand("{var}", &vars).unwrap(), "value");
    assert_eq!(expand("{hello}", &vars).unwrap(), "Hello%20World%21");
    assert_eq!(expand("{+hello}", &vars).unwrap(), "Hello%20World!");
    assert_eq!(expand("{#hello}", &vars).unwrap(), "#Hello%20World!");
    assert_eq!(expand("{.hello}", &vars).unwrap(), ".Hello%20World%21");
    assert_eq!(expand("{/var}", &vars).unwrap(), "/value");
    assert_eq!(expand("{;var}", &vars).unwrap(), ";var=value");
    assert_eq!(expand("{?var}", &vars).unwrap(), "?var=value");
    assert_eq!(expand("{&var}", &vars).unwrap(), "&var=value");
    // Prefix modifier truncates before encoding (§3.2.1).
    assert_eq!(expand("{var:3}", &vars).unwrap(), "val");
}

#[test]
fn reserved_characters_in_untrusted_values_are_escaped_by_safe_operators() {
    // An attacker-shaped path parameter: it tries to grow a
    // path segment, start a query and start a fragment.
    let hostile = [("id", "a/b?x=1#frag")];
    assert_eq!(
        expand("/users/{id}", &hostile).unwrap(),
        "/users/a%2Fb%3Fx%3D1%23frag"
    );
    assert_eq!(
        expand("/users{/id}", &hostile).unwrap(),
        "/users/a%2Fb%3Fx%3D1%23frag"
    );
    // Reserved expansion passes the same value through raw —
    // the exact failure the policy exists to forbid.
    assert_eq!(
        expand("/users/{+id}", &hostile).unwrap(),
        "/users/a/b?x=1#frag"
    );
    assert_eq!(
        expand("/users{#id}", &hostile).unwrap(),
        "/users#a/b?x=1#frag"
    );
}

#[test]
fn audit_flags_reserved_expansion_of_untrusted_vars() {
    let violations = audit("/users/{+id}", Some(2), &["id"]);
    assert_eq!(
        violations,
        vec![Violation::ReservedExpansionForUntrusted {
            var: "id".to_string(),
            operator: Operator::Reserved,
        }]
    );
    let violations = audit("/users{#id}", Some(2), &["id"]);
    assert_eq!(
        violations,
        vec![Violation::ReservedExpansionForUntrusted {
            var: "id".to_string(),
            operator: Operator::Fragment,
        }]
    );
    // Reserved expansion of a *trusted* (server-controlled)
    // variable is legitimate and passes.
    assert!(audit("/static/{+path}", Some(2), &["id"]).is_empty());
    // Simple and path expansion of the untrusted var pass.
    assert!(audit("/users/{id}", Some(1), &["id"]).is_empty());
    assert!(audit("/users{/id}", Some(3), &["id"]).is_empty());
}

#[test]
fn audit_requires_an_explicit_correct_level_declaration() {
    // No declaration at all.
    assert_eq!(
        audit("/users/{id}", None, &["id"]),
        vec![Violation::UndeclaredLevel { required: 1 }]
    );
    // Declared below the level actually relied on.
    assert_eq!(
        audit("/search{?q,page}", Some(1), &[]),
        vec![Violation::LevelMismatch {
            declared: 1,
            required: 3
        }]
    );
    // Declared above it is still a wrong declaration.
    assert_eq!(
        audit("/users/{id}", Some(3), &["id"]),
        vec![Violation::LevelMismatch {
            declared: 3,
            required: 1
        }]
    );
    // Exact declarations pass.
    assert!(audit("/search{?q,page}", Some(3), &[]).is_empty());
    assert!(audit("/files/{name:8}", Some(4), &[]).is_empty());
}

#[test]
fn audit_and_parse_reject_malformed_templates() {
    assert_eq!(
        audit("/users/{id", Some(1), &[]),
        vec![Violation::Parse(ParseError::UnclosedExpression)]
    );
    assert_eq!(
        audit("/users/{}", Some(0), &[]),
        vec![Violation::Parse(ParseError::EmptyExpression)]
    );
    assert_eq!(
        audit("/users/{=id}", Some(3), &[]),
        vec![Violation::Parse(ParseError::InvalidChar('='))]
    );
    assert_eq!(
        audit("/users/{id:0}", Some(4), &[]),
        vec![Violation::Parse(ParseError::InvalidPrefix("0".to_string()))]
    );
    assert!(expand("{missing}", &[]).is_err());
}
