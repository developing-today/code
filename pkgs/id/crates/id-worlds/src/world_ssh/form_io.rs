//! Form-answer input helpers for the SSH shell: the retry-token
//! alias and the startup-probe-aware byte fetch. Split out of
//! `world_ssh.rs` to keep that module under the production line
//! limit (#1411).

use std::collections::VecDeque;

use tokio::sync::mpsc;

use crate::world_presentation::FormSurface;

use super::{Inbound, MAX_FORM_RESPONSE_BYTES, SshInputFrame, SshProbe, terminal_text};
use crate::world_terminal::ProbeOutcome;

/// The retry alias recorded for a rejected form answer:
/// `(form_id, view_token, current_token)`.
///
/// `view_token` is the token the guest's view still renders. A guest may
/// keep rendering its original token across repeated rejections while
/// each rejection advances the host-issued retry token, so when the
/// rejected answer carried the current retry token, the ORIGINAL view
/// token stays the alias; otherwise the rejected token starts a fresh
/// alias. Losing the original alias makes the next unchanged redraw
/// overwrite the active form with the stale token, and even a corrected
/// answer is then refused as `stale_presentation` (Codex P2, PR #8928).
pub(super) fn form_retry_alias(
    existing: Option<&(String, String, String)>,
    form_id: &str,
    rejected_token: &str,
    new_token: &str,
) -> (String, String, String) {
    let view_token = match existing {
        Some((retry_id, view_token, current_token))
            if retry_id.as_str() == form_id && current_token.as_str() == rejected_token =>
        {
            view_token.clone()
        }
        _ => rejected_token.to_owned(),
    };
    (form_id.to_owned(), view_token, new_token.to_owned())
}

/// Tokens that must remain suppressed after a form is accepted: its current
/// host token and both sides of the active retry alias, when present.
pub(super) fn form_closed_aliases(
    form_id: &str,
    current_token: &str,
    retry_alias: Option<&(String, String, String)>,
) -> Vec<String> {
    let mut tokens = vec![current_token.to_owned()];
    if let Some((retry_id, view_token, retry_token)) = retry_alias
        && retry_id == form_id
    {
        for token in [view_token, retry_token] {
            if !tokens.iter().any(|known| known == token) {
                tokens.push(token.clone());
            }
        }
    }
    tokens
}

/// An exactly unchanged form needs no repaint: preserving the terminal's
/// existing prompt keeps already-echoed partial input visible.
pub(super) fn form_view_is_unchanged(active: Option<&FormSurface>, incoming: &FormSurface) -> bool {
    active == Some(incoming)
}

/// When a form answer ended with CR, swallow its LF before resuming normal
/// input. Returns false only when the LF may still arrive in a later packet.
pub(super) fn discard_form_lf_after_cr(
    backlog: &mut std::collections::VecDeque<u8>,
    after_cr: &mut bool,
) -> bool {
    if !*after_cr {
        return true;
    }
    match backlog.front() {
        Some(b'\n') => {
            backlog.pop_front();
        }
        Some(_) => {}
        None => return false,
    }
    *after_cr = false;
    true
}

/// Take an encoded form answer that was persisted before an await, making the
/// next `recv` return it even if the previous receive future was cancelled.
pub(super) fn take_pending_form_answer(pending: &mut Option<String>) -> Option<Inbound> {
    pending.take().map(Inbound::Text)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum FormInputProgress {
    Pending {
        echo: Vec<u8>,
    },
    Complete {
        line: Vec<u8>,
        echo: Vec<u8>,
    },
    Invalid {
        message: &'static str,
        echo: Vec<u8>,
    },
}

/// Echo a printable ASCII byte immediately or complete only the pending UTF-8
/// scalar. The accumulated answer is validated once, when its line is submitted.
fn echo_form_byte(byte: u8, pending: &mut Vec<u8>, echo: &mut Vec<u8>) {
    if pending.is_empty() {
        if byte.is_ascii() {
            if byte.is_ascii_graphic() || byte == b' ' {
                echo.push(byte);
            }
            return;
        }
        if matches!(byte, 0xc2..=0xdf | 0xe0..=0xef | 0xf0..=0xf4) {
            pending.push(byte);
        }
        return;
    }

    if byte & 0xc0 != 0x80 {
        pending.clear();
        echo_form_byte(byte, pending, echo);
        return;
    }
    pending.push(byte);
    let expected = match pending.first().copied() {
        Some(0xc2..=0xdf) => 2,
        Some(0xe0..=0xef) => 3,
        Some(0xf0..=0xf4) => 4,
        _ => {
            pending.clear();
            return;
        }
    };
    if pending.len() < expected {
        return;
    }
    if let Ok(text) = std::str::from_utf8(pending) {
        echo.extend_from_slice(terminal_text(text).as_bytes());
    }
    pending.clear();
}

/// Discard an invalid/overlong input suffix through one line terminator,
/// preserving later bytes and CRLF state for the next read.
pub(super) fn discard_form_input_line(backlog: &mut VecDeque<u8>, after_cr: &mut bool) -> bool {
    while let Some(byte) = backlog.pop_front() {
        let swallowed_lf = std::mem::take(after_cr);
        if byte == b'\n' && swallowed_lf {
            continue;
        }
        match byte {
            b'\r' => {
                *after_cr = true;
                return true;
            }
            b'\n' => return true,
            _ => {}
        }
    }
    false
}

/// Consume queued form bytes through at most one line terminator. Remaining
/// packet bytes stay in the queue for the next form answer or world input.
pub(super) fn consume_form_input(
    backlog: &mut VecDeque<u8>,
    line: &mut Vec<u8>,
    after_cr: &mut bool,
    echo_pending: &mut Vec<u8>,
) -> FormInputProgress {
    let mut echo = Vec::new();
    while let Some(byte) = backlog.pop_front() {
        let swallowed_lf = std::mem::take(after_cr);
        if byte == b'\n' && swallowed_lf {
            continue;
        }
        match byte {
            b'\r' | b'\n' => {
                *after_cr = byte == b'\r';
                echo_pending.clear();
                echo.extend_from_slice(b"\r\n");
                return FormInputProgress::Complete {
                    line: std::mem::take(line),
                    echo,
                };
            }
            0x08 | 0x7f => {
                echo_pending.clear();
                if std::str::from_utf8(line).is_err() {
                    while !line.is_empty() && std::str::from_utf8(line).is_err() {
                        line.pop();
                    }
                } else if let Some(last) = std::str::from_utf8(line)
                    .ok()
                    .and_then(|line| line.char_indices().next_back().map(|(index, _)| index))
                {
                    line.truncate(last);
                    echo.extend_from_slice(b"\x08 \x08");
                }
            }
            byte if byte.is_ascii_control() => {
                line.clear();
                echo_pending.clear();
                return FormInputProgress::Invalid {
                    message: "form input cannot contain control characters",
                    echo,
                };
            }
            byte if line.len() < MAX_FORM_RESPONSE_BYTES => {
                line.push(byte);
                echo_form_byte(byte, echo_pending, &mut echo);
            }
            _ => {
                line.clear();
                echo_pending.clear();
                return FormInputProgress::Invalid {
                    message: "form response line is too large",
                    echo,
                };
            }
        }
    }
    FormInputProgress::Pending { echo }
}

/// One fetched input unit for the form collector.
pub(super) enum FormBytes {
    Bytes(Vec<u8>),
    Resize(SshInputFrame),
    Closed,
}

/// Fetch the next input unit while the startup probe window is open,
/// routing bytes through the probe demultiplexer so terminal capability
/// replies never reach the caller as input.
///
/// A form can become active before the terminal answers the startup
/// probe burst (the burst is sent before `run_session`). Feeding those
/// replies to the form collector would flag a normal cursor-position
/// reply as invalid control input and leave its tail in the answer
/// line, corrupting the user's first answer (Codex P2, PR #8928). On
/// the probe deadline the window closes and any held bytes — partial
/// prefixes that turned out to be user input — are returned. Without
/// an open probe this is a plain frame read.
pub(super) async fn recv_bytes_through_probe(
    frames: &mut mpsc::Receiver<SshInputFrame>,
    probe: &mut Option<SshProbe>,
    probe_outcome: &mut Option<ProbeOutcome>,
) -> FormBytes {
    loop {
        let Some(deadline) = probe.as_ref().map(|probe| probe.deadline) else {
            return match frames.recv().await {
                Some(SshInputFrame::Bytes(bytes)) => FormBytes::Bytes(bytes),
                Some(resize @ SshInputFrame::Resize(..)) => FormBytes::Resize(resize),
                None => FormBytes::Closed,
            };
        };
        // Cancel-safe like the raw-mode probe loop in `recv`: the probe
        // stays in place across the await, and its demux holds any
        // partial reply bytes between calls.
        let received = tokio::select! {
            frame = frames.recv() => Some(frame),
            () = tokio::time::sleep_until(deadline) => None,
        };
        match received {
            Some(Some(SshInputFrame::Bytes(bytes))) => {
                let input = probe
                    .as_mut()
                    .map_or_else(Vec::new, |probe| probe.demux.push(&bytes));
                if !input.is_empty() {
                    return FormBytes::Bytes(input);
                }
            }
            Some(Some(resize @ SshInputFrame::Resize(..))) => {
                return FormBytes::Resize(resize);
            }
            Some(None) => return FormBytes::Closed,
            None => {
                let held = match probe.take() {
                    Some(mut probe) => {
                        let tier = probe.demux.tier();
                        tracing::debug!(
                            ?tier,
                            "terminal capability probe closed; Tier 3 fallback stays active"
                        );
                        // The outcome is retained even on this path, so
                        // kitty activation (#787 Slice E) can still read
                        // the detected support once the form closes.
                        *probe_outcome = Some(probe.demux.outcome());
                        probe.demux.expire()
                    }
                    None => Vec::new(),
                };
                if !held.is_empty() {
                    return FormBytes::Bytes(held);
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::VecDeque;

    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn form_retry_alias_preserves_original_view_token_across_repeated_rejections(
            form_id in "[a-z0-9_-]{1,16}",
            tokens in proptest::collection::vec("[a-z0-9]{1,12}", 2..8),
        ) {
            let mut alias: Option<(String, String, String)> = None;
            let original_view = tokens[0].clone();
            for pair in tokens.windows(2) {
                let next = form_retry_alias(alias.as_ref(), &form_id, &pair[0], &pair[1]);
                prop_assert_eq!(&next.0, &form_id);
                prop_assert_eq!(&next.1, &original_view);
                prop_assert_eq!(&next.2, &pair[1]);
                alias = Some(next);
            }
        }

        #[test]
        fn form_closed_aliases_contains_unique_tokens_and_ignores_other_forms(
            form_id in "[a-z0-9]{1,10}",
            other_form in "[a-z0-9]{1,10}",
            current in "[a-z0-9]{1,10}",
            view in "[a-z0-9]{1,10}",
            retry in "[a-z0-9]{1,10}",
        ) {
            let matching = (form_id.clone(), view.clone(), retry.clone());
            let closed = form_closed_aliases(&form_id, &current, Some(&matching));
            prop_assert!(closed.contains(&current));
            prop_assert!(closed.contains(&view));
            prop_assert!(closed.contains(&retry));
            let unique: std::collections::BTreeSet<&String> = closed.iter().collect();
            prop_assert_eq!(unique.len(), closed.len());

            if other_form != form_id {
                let foreign = (other_form, view, retry);
                let foreign_closed = form_closed_aliases(&form_id, &current, Some(&foreign));
                prop_assert_eq!(foreign_closed, vec![current]);
            }
        }

        #[test]
        fn discard_form_lf_after_cr_swallows_at_most_one_lf(
            tail in proptest::collection::vec(any::<u8>(), 0..32),
            prefix_lf in any::<bool>(),
        ) {
            let mut backlog = VecDeque::new();
            if prefix_lf {
                backlog.push_back(b'\n');
            }
            backlog.extend(&tail);
            let mut after_cr = true;
            let resolved = discard_form_lf_after_cr(&mut backlog, &mut after_cr);
            if !prefix_lf && tail.is_empty() {
                prop_assert!(!resolved);
                prop_assert!(after_cr);
            } else {
                prop_assert!(resolved);
                prop_assert!(!after_cr);
                if prefix_lf {
                    let expected: Vec<u8> = tail;
                    prop_assert_eq!(backlog.into_iter().collect::<Vec<u8>>(), expected);
                }
            }
        }

        #[test]
        fn consume_form_input_completes_printable_ascii_lines_and_preserves_trailing_backlog(
            payload in "[ -~]{0,128}",
            crlf in any::<bool>(),
            trailing in proptest::collection::vec(any::<u8>(), 0..16),
        ) {
            prop_assume!(payload.len() <= MAX_FORM_RESPONSE_BYTES);
            let mut backlog = VecDeque::from(payload.as_bytes().to_vec());
            if crlf {
                backlog.push_back(b'\r');
                backlog.push_back(b'\n');
            } else {
                backlog.push_back(b'\n');
            }
            backlog.extend(&trailing);

            let mut line = Vec::new();
            let mut after_cr = false;
            let mut echo_pending = Vec::new();
            let progress = consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending);
            match progress {
                FormInputProgress::Complete { line: out, echo } => {
                    prop_assert_eq!(out, payload.as_bytes());
                    prop_assert!(echo.ends_with(b"\r\n"));
                    prop_assert!(line.is_empty());
                    prop_assert!(echo_pending.is_empty());
                    if crlf {
                        prop_assert!(after_cr);
                        let _ = discard_form_lf_after_cr(&mut backlog, &mut after_cr);
                    }
                    prop_assert_eq!(backlog.into_iter().collect::<Vec<u8>>(), trailing);
                }
                other => prop_assert!(false, "expected Complete, got {other:?}"),
            }
        }

        #[test]
        fn consume_form_input_rejects_non_terminating_ascii_controls(
            prefix in "[a-zA-Z0-9 ]{0,32}",
            ctrl in (0_u8..0x20).prop_filter("non-cr-lf-bs", |&b| !matches!(b, b'\r' | b'\n' | 0x08)),
        ) {
            let mut backlog = VecDeque::from(prefix.into_bytes());
            backlog.push_back(ctrl);
            let mut line = Vec::new();
            let mut after_cr = false;
            let mut echo_pending = Vec::new();
            let progress = consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending);
            prop_assert!(
                matches!(progress, FormInputProgress::Invalid { .. }),
                "non-terminating ASCII controls must invalidate form input"
            );
            prop_assert!(line.is_empty());
            prop_assert!(echo_pending.is_empty());
        }

        #[test]
        fn consume_form_input_rejects_lines_over_max_response_bytes(extra in 1_usize..16) {
            let mut backlog = VecDeque::from(vec![b'a'; MAX_FORM_RESPONSE_BYTES.saturating_add(extra)]);
            let mut line = Vec::new();
            let mut after_cr = false;
            let mut echo_pending = Vec::new();
            let progress = consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending);
            prop_assert!(
                matches!(progress, FormInputProgress::Invalid { .. }),
                "oversized form input must be invalid"
            );
            prop_assert!(line.is_empty());
            prop_assert!(echo_pending.is_empty());
        }
    }
}
