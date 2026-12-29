# Research Supplement: RFC 5230 -- Sieve Email Filtering: Vacation Extension

- **Track / Cells**: Track C (`C652-C654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Showalter and N. Freed (Ed.), _Sieve Email Filtering: Vacation Extension_, RFC 5230 (Standards Track, SIEVE WG), January 2008, <https://www.rfc-editor.org/info/rfc5230/> (DOI: `10.17487/RFC5230`)
- **Updated By**: RFC 8580 (_Sieve Extension: File Carbon Copy (FCC)_)
- **Related Standards**: RFC 5228 (_Sieve_), RFC 3834 (_Recommendations for Automatic Responses to Electronic Mail_)

## 1. Executive Summary

RFC 5230 defines the `"vacation"` Sieve capability, adding the `vacation` action for generating automatic out-of-office replies during final mail delivery. Because naive auto-responders easily cause mail loops, backscatter, and mailing-list floods, RFC 5230 bakes strict rate-limiting, recipient-matching, and loop-suppression invariants directly into the specification.

## 2. Core Parameters & Safety Invariants (Section 4)

1. **`:days <number>` Rate-Limiting (Section 4.1)**:
   - Specifies the suppression window (in days) during which the same sender address will not receive another identical vacation reply.
   - Standard minimum is `1` day (sites MAY configure a different minimum `> 0`); site-configured maximum **MUST** be `> 7` and **SHOULD** be `> 30`.
   - When `:days` is omitted, the default is `max(7, site_min)`.
2. **Personal-Message Requirement & `:addresses` (Section 4.5)**:
   - `vacation` **MUST NOT** respond unless one of the recipient user's own email addresses (or an address explicitly listed via `:addresses`) appears in `To`, `Cc`, `Bcc`, `Resent-To`, `Resent-Cc`, or `Resent-Bcc` of the incoming message.
   - This prevents replying to mailing lists, BCC-only blasts, or alias distributions where the user was not directly addressed.
3. **Loop & Auto-Responder Suppression (RFC 3834 Alignment)**:
   - Implementations suppress replies to messages with empty reverse-paths (`MAIL FROM:<>`), `Auto-Submitted` headers (other than `no`), mailing-list headers (RFC 2369 / RFC 2919 `List-*`), or well-known administrative addresses (e.g., `MAILER-DAEMON`, `postmaster`, `owner-*`).
   - Generated vacation replies carry `Auto-Submitted: auto-replied` and an empty envelope sender (`<>`) per RFC 3834 so downstream auto-responders do not reply back.
4. **Action Interactions (Section 4.7)**:
   - `vacation` does **not** cancel Sieve's implicit `keep`.
   - `vacation` can execute **at most once per script**: executing a second `vacation` action in the same script **MUST** fail with an error.
   - Compatible with `keep`, `fileinto`, `redirect`, and `discard`; **incompatible** with `reject` and `refuse`.
