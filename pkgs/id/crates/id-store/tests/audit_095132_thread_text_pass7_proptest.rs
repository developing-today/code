//! Pass 7 property-based integration tests for `id_store::thread_text`
//! (`parse_command`, `format_command`, whitespace invariance, blob-hint
//! validation, and `ThreadTextError::Syntax` rejection on malformed inputs).

use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hex32(bytes: [u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `accept`, `withdraw`, and `resolve <thread> no-action` round-trip
    /// losslessly between `parse_command` and `format_command`, and remain
    /// invariant to surrounding / internal whitespace.
    #[test]
    fn prop_accept_withdraw_and_no_action_roundtrip(
        h_bytes in any::<[u8; 32]>(),
        pad_left in "[ \t]{0,4}",
        pad_mid in "[ \t]{1,4}",
        pad_right in "[ \t]{0,4}",
    ) {
        let h = hex32(h_bytes);

        let accept_cmd = ThreadCommand::Accept {
            proposal: Hash::from_bytes(h_bytes),
        };
        let accept_str = format_command(&accept_cmd)
            .map_err(|e| TestCaseError::fail(format!("format accept: {e}")))?;
        prop_assert_eq!(accept_str.as_str(), format!("accept {h}"));
        let parsed_accept = parse_command(&format!("{pad_left}accept{pad_mid}{h}{pad_right}"))
            .map_err(|e| TestCaseError::fail(format!("parse accept: {e}")))?;
        prop_assert_eq!(parsed_accept, accept_cmd);

        let withdraw_line = format!("{pad_left}withdraw{pad_mid}{h}{pad_right}");
        let withdraw_cmd = parse_command(&withdraw_line)
            .map_err(|e| TestCaseError::fail(format!("parse withdraw: {e}")))?;
        let withdraw_fmt = format_command(&withdraw_cmd)
            .map_err(|e| TestCaseError::fail(format!("format withdraw: {e}")))?;
        prop_assert_eq!(withdraw_fmt.as_str(), format!("withdraw {h}"));
        prop_assert_eq!(parse_command(&withdraw_fmt), Ok(withdraw_cmd));

        let no_action_line = format!("{pad_left}resolve{pad_mid}{h}{pad_mid}no-action{pad_right}");
        let no_action_cmd = parse_command(&no_action_line)
            .map_err(|e| TestCaseError::fail(format!("parse no-action: {e}")))?;
        let no_action_fmt = format_command(&no_action_cmd)
            .map_err(|e| TestCaseError::fail(format!("format no-action: {e}")))?;
        prop_assert_eq!(no_action_fmt.as_str(), format!("resolve {h} no-action"));
        prop_assert_eq!(parse_command(&no_action_fmt), Ok(no_action_cmd));
    }

    /// `resolve <thread> edit <obj>/<author> <edit>`, `resolve <thread> decision <blob>`,
    /// `reject <proposal> because <blob>`, and `propose ... [supersedes ...]`
    /// round-trip losslessly through `parse_command` and `format_command`.
    #[test]
    fn prop_complex_commands_roundtrip(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        c in any::<[u8; 32]>(),
        d in any::<[u8; 32]>(),
        hint in proptest::option::of("[a-z0-9._-]{1,12}"),
        has_supersedes in any::<bool>(),
    ) {
        let ha = hex32(a);
        let hb = hex32(b);
        let hc = hex32(c);
        let hd = hex32(d);
        let obj = format!("{hb}/{hc}");
        let blob = match &hint {
            Some(h) => format!("{hb}/{hc}@{h}"),
            None => format!("{hb}/{hc}"),
        };

        let edit_line = format!("resolve {ha} edit {obj} {hd}");
        let edit_cmd = parse_command(&edit_line)
            .map_err(|e| TestCaseError::fail(format!("parse edit: {e}")))?;
        let edit_fmt = format_command(&edit_cmd)
            .map_err(|e| TestCaseError::fail(format!("format edit: {e}")))?;
        prop_assert_eq!(edit_fmt, edit_line);

        let dec_line = format!("resolve {ha} decision {blob}");
        let dec_cmd = parse_command(&dec_line)
            .map_err(|e| TestCaseError::fail(format!("parse decision: {e}")))?;
        let dec_fmt = format_command(&dec_cmd)
            .map_err(|e| TestCaseError::fail(format!("format decision: {e}")))?;
        prop_assert_eq!(dec_fmt, dec_line);

        let rej_line = format!("reject {ha} because {blob}");
        let rej_cmd = parse_command(&rej_line)
            .map_err(|e| TestCaseError::fail(format!("parse reject: {e}")))?;
        let rej_fmt = format_command(&rej_cmd)
            .map_err(|e| TestCaseError::fail(format!("format reject: {e}")))?;
        prop_assert_eq!(rej_fmt, rej_line);

        let prop_line = if has_supersedes {
            format!("propose {obj} base {ha} content {blob} thread {hd} supersedes {hc}")
        } else {
            format!("propose {obj} base {ha} content {blob} thread {hd}")
        };
        let prop_cmd = parse_command(&prop_line)
            .map_err(|e| TestCaseError::fail(format!("parse propose: {e}")))?;
        let prop_fmt = format_command(&prop_cmd)
            .map_err(|e| TestCaseError::fail(format!("format propose: {e}")))?;
        prop_assert_eq!(prop_fmt, prop_line);
    }

    /// Empty/whitespace lines, empty `@` hints, bad hex lengths, and unknown
    /// verbs fail with `ThreadTextError::Syntax`, while `USAGE` lists all verbs.
    #[test]
    fn prop_malformed_lines_rejected_as_syntax(
        ws in "[ \t\r\n]{0,8}",
        bad_verb in "[a-z]{1,12}",
        short_hex in "[0-9a-f]{1,62}",
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        for verb in ["propose", "resolve", "reject", "withdraw", "accept"] {
            prop_assert!(USAGE.contains(verb));
        }

        prop_assert!(matches!(parse_command(&ws), Err(ThreadTextError::Syntax(_))));
        let short_accept = format!("accept {short_hex}");
        prop_assert!(matches!(
            parse_command(&short_accept),
            Err(ThreadTextError::Syntax(_))
        ));

        let ha = hex32(a);
        let hb = hex32(b);
        let empty_hint = format!("resolve {ha} decision {ha}/{hb}@");
        prop_assert!(matches!(
            parse_command(&empty_hint),
            Err(ThreadTextError::Syntax(_))
        ));

        if !matches!(
            bad_verb.as_str(),
            "propose" | "resolve" | "reject" | "withdraw" | "accept"
        ) {
            let bad_line = format!("{bad_verb} {ha}");
            prop_assert!(matches!(
                parse_command(&bad_line),
                Err(ThreadTextError::Syntax(_))
            ));
        }
    }
}
