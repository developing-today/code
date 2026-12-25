# Research Supplement: RFC 9671 - Sieve Extension for Processing Calendar Attachments

- **Batch / Track**: 21513-b669 / Track A (A886-A888)
- **Primary Source**: IETF RFC 9671, *Sieve Email Filtering: Extension for Processing Calendar Attachments*, Proposed Standard, October 2024
- **Authors**: K. Murchison, R. Signes, M. Horsfall
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9671/ (DOI: 10.17487/RFC9671)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9671 defines the `"processcalendar"` Sieve mail filtering extension, enabling mail delivery agents to inspect incoming messages for MIME-encapsulated machine-readable calendar attachments (invitations, replies, and cancellations) and automatically create, update, or remove events in a user's calendar while enforcing strict authorization, single-execution, and anti-abuse guardrails.

## 2. Extension Semantics & Guardrails

### 2.1 Action Behavior & Tagged Arguments

- **Core Action**: `processcalendar` scans the delivered message for supported calendar MIME parts and applies valid scheduling operations (invites, attendee replies, cancellations) to the target calendar store.
- **`:deletecancelled`**: Controls cancellation handling -- when present, cancelled events are removed from the calendar rather than retained in a cancelled state.
- **`:organizers`**: Validates the calendar object's `ORGANIZER` `mailto:` `addr-spec` against an external list (e.g., trusted contacts or allowlist) before mutating the user's calendar, preventing unsolicited calendar spam injection.
- **Outcome Reporting**: Exposes structured execution outcomes (`"no_action"`, `"added"`, `"updated"`, `"error"`, along with an optional diagnostic reason string) so downstream Sieve rules can branch or tag messages without guessing side effects.

### 2.2 Execution Invariants & Action Compatibility

- **Single Execution Per Script**: `processcalendar` is constrained to execute at most once per Sieve script evaluation, avoiding duplicate calendar mutations or conflicting side effects across branches.
- **Implicit Keep Preserved**: Running `processcalendar` does not cancel Sieve's implicit keep; the email itself remains delivered unless another explicit disposition action (such as `fileinto` or `discard`) handles it.
- **Rejection Incompatibility**: Incompatible with `reject` and `ereject` (RFC 5429) -- a script must not simultaneously mutate calendar state from a message and reject delivery of that message.

### 2.3 Security & Abuse Prevention

- **Malicious Attachment Refusal**: Implementations must refuse to process malformed or malicious calendar attachments to prevent automated calendar flooding, phishing payloads, or parser denial-of-service attacks during unattended mail delivery.
- **Allowlist Enforcement**: Combining `:organizers` with spam-score gating before invoking `processcalendar` ensures untrusted senders cannot silently populate a recipient's schedule.

## 3. Architectural Applicability to developing-today/code

- **Idempotent Single-Execution Side Effects**: Enforcing at-most-once execution and structured outcome codes (`no_action`, `added`, `updated`, `error`) is a clean pattern for automated webhook and message-ingestion pipelines.
- **Explicit Allowlist Gate Before State Mutation**: Requiring caller/organizer verification prior to mutating user state mirrors zero-trust ingestion controls for external payloads.
- **Non-Destructive Default Disposition**: Preserving the original message (implicit keep) while rejecting incompatible terminal actions (`reject`/`ereject`) prevents silent data loss when automated side effects run.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
