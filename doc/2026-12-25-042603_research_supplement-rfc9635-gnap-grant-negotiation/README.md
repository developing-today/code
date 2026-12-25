# Research Supplement: RFC 9635 -- Grant Negotiation and Authorization Protocol (GNAP)

- **Batch**: `21513-b662` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I874-I876`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9635, *Grant Negotiation and Authorization Protocol (GNAP)* (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9635/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9635 defines the Grant Negotiation and Authorization Protocol (GNAP), an IETF Standards Track mechanism for delegating authorization to a client software instance and returning both API access artifacts and subject information directly to that client.

Key architectural roles and protocol primitives specified in RFC 9635:

- **Explicit role separation**: Distinguishes the **Resource Owner (RO)** (who holds authority to grant or deny operations, manually or via organizational rules), the **End User** (the natural person operating the client instance, who may or may not be the RO), the **Authorization Server (AS)**, the **Resource Server (RS)**, and the **Client Instance**.
- **Privilege delegation and grants**: Formalizes a *grant* as permitting a client instance to receive attributes or exercise delegated rights to a protected resource at a specific time and duration, separating rights, privileges, and subject assertions.
- **Structured JSON grant requests**: Client instances initiate grants by posting a JSON object specifying `access_token` (required when requesting one or more access tokens with fine-grained rights), `subject` (required when requesting subject information directly from the AS), and `client` identity/key material.
- **Flexible interaction modes**: Supports decoupled and constrained-device flows such as User Code Interaction (Section 1.6.3), where a client displays a short human-readable code for the user to enter at an AS URI without assuming browser redirects.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` capability delegation (`id-caps`), headless/TUI/Android pairing, and third-party app authorization:

1. **RO vs. End-User decoupling**: Modeling the operator of a client instance separately from the authority owning a resource aligns directly with `pkgs/id` scoped delegation and multi-device/multi-actor authority boundaries.
2. **Non-browser device flows**: GNAP's user-code interaction pattern provides a clean standards-track reference for pairing CLI, TUI, and embedded `id` clients where browser redirect callbacks are unavailable or undesirable.
3. **Structured rights negotiation**: Requesting explicit structured `access_token` rights rather than flat space-delimited scope strings maps naturally onto `id-caps` typed capability grants.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9635/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track comparison of GNAP JSON rights objects against `id-caps` grant schemas under `#21513`.
