# Research Supplement: RFC 6131 -- Sieve Vacation Extension: Seconds Parameter

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track C (`C694-C696`)
- **Batch**: `21513-b523` (`offset-producer-seat`)
- **Canonical Sources**:
  - RFC 6131 (Sieve Vacation Extension: "Seconds" Parameter): https://www.rfc-editor.org/rfc/rfc6131
  - RFC 5230 (Sieve Email Filtering: Vacation Extension): https://www.rfc-editor.org/rfc/rfc5230

## Overview

RFC 6131 defines the `vacation-seconds` capability for the Sieve mail-filtering language, extending RFC 5230 (`vacation`) by adding a `:seconds <number>` tagged argument to the `vacation` action. Whereas RFC 5230 restricted the minimum repeat-suppression interval to whole days (`:days 1`, i.e., 86,400 seconds), RFC 6131 permits sub-day intervals (including `0`, meaning respond to every matching message without duplicate suppression) for automated ticketing, helpdesk acknowledgments, and short-window out-of-office responders.

## Protocol and Syntax Rules

1. **Capability Requirement**: A script using `:seconds` MUST declare `"vacation-seconds"` in its `require` list; per RFC 6131 Section 2, requiring `"vacation-seconds"` implicitly implies `"vacation"` (implementations MUST NOT reject scripts that require only `"vacation-seconds"`).
2. **Mutual Exclusion**: The `:days` and `:seconds` tagged arguments MUST NOT appear together on the same `vacation` action; doing so is a syntax/compile-time error.
3. **Site Policy Clamping**: Just as RFC 5230 defines site minimum and maximum limits for `:days`, RFC 6131 allows sites to enforce a configurable minimum (which may be `0`) and maximum (recommended at least 30 days / 2,592,000 seconds) for `:seconds`. Out-of-range values are silently clamped to the site floor or ceiling rather than failing script execution.

## Operational and Loop-Prevention Notes

- **Auto-Responder Safety**: Setting `:seconds 0` disables per-sender rate-limiting history; deployments permitting `:seconds 0` rely heavily on RFC 5230 loop-prevention guards (suppressing replies to empty reverse-paths `<>`, `Auto-Submitted` non-`no` headers, `List-*` headers, and mailing-list senders) to prevent mail storms.
