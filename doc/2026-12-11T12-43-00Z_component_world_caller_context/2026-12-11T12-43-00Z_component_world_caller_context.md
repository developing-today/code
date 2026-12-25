# Hosted world caller-context signer

Implements the signer building block of #21827, under #3898 and #5528. The recorded #21827 decision requires a short-lived, audience-bound signed context after Worker bearer authentication and active binding/account checks. This slice does not add a route, service binding, Rust verifier, or enable any world session.

Use standard compact JWS HS256 with dedicated type `id-world-caller+jwt` and an operator-provisioned random secret of at least 32 bytes. Every verifier holding this HMAC secret can also mint contexts; provision it only within this mutually trusted service pair (use asymmetric signing if that trust boundary broadens). A 30-second lifetime bounds but does not eliminate replay or post-revocation use. Claims bind issuer, audience, binding identity, jurisdiction, issue time and expiry. Lifetime is fixed to 30 seconds. Only a server-resolved FrontDoorCaller may supply identity; request headers, frames and query strings are not inputs. The future route must call this only after active binding/account checks, strip client contexts and never log tokens. The Rust verifier must pin HS256, issuer/audience, enforce time and validate jurisdiction before populating SessionIo. Transport remains fail-closed until that exists. This is a reusable signing primitive, not proof of active-account validation by itself.

Verified when: existing hosted-worker front-door-auth tests independently verify the MAC with Web Crypto and assert exact identity/time claims across all three supported jurisdictions, wrong-key and payload-tamper rejection, and rejection of missing/short keys and invalid configuration. The initial stub must fail the issuance oracle; run tests remotely through Fleet. No new dependency.

## Rust verification slice

`id-worlds::world_caller_context::WorldCallerContextVerifier` verifies the same compact JWS before a future adapter supplies identity to a world session. It pins HS256 and `id-world-caller+jwt`, the configured issuer and audience, a 32-byte minimum key, the 32-character lowercase hexadecimal binding id, the `us` / `eu` / `fedramp` jurisdictions, and a fixed 30-second lifetime. It rejects unknown or duplicate JSON fields and returns one public invalid-context error for every token failure. It does not create or enable a transport; missing authenticated route integration remains fail-closed.

Verified when: Rust unit tests exercise valid identities for every supported jurisdiction, independent wrong-key and payload-tamper failures, header and claim pinning, expiry and lifetime boundaries, malformed identity, duplicate/unknown claims, and verifier configuration. Run `cargo test --locked -p id-worlds --lib` from `pkgs/id` through Fleet.

---

## 2026-12-12T12-34-26Z Update: Worker-to-Rust world-session bridge

For #21827, extend the authenticated hosted Worker front door to proxy the existing world transports: WebSocket `GET /ws/world` and HTTPS fallback `POST|DELETE /id/session/{id}` plus `GET /id/session/{id}/stream`. The route runs only after `authenticateFrontDoor`, the central binding/account-active check, tenant-jurisdiction consistency, and lifecycle refusal. It mints the existing 30-second `id-world-caller+jwt` from that server-resolved caller context and forwards the request to an optional `WORLD_SESSION_SERVICE` binding.

Before forwarding, consume the bearer and strip caller-supplied binding/jurisdiction/context headers plus identity/jurisdiction query overrides; preserve the transport method, path, non-identity session parameters, request body, and WebSocket upgrade. The service binding and context configuration are optional in the local-only Worker Env; absent values fail closed with a generic service error. Do not add a live binding, secret value, or deployment configuration in this source slice.

This Worker bridge supplies the signed context but does not itself enforce the Rust `SessionIo` partition gate. The downstream Rust adapter must verify the header with `WorldCallerContextVerifier` before setting the server-resolved caller jurisdiction; partitioned sessions remain fail-closed until that adapter integration is present.

Verified when: front-door tests route WSS, HTTPS POST and SSE fallback through a fake service only for an active caller; independently verify the signed binding/jurisdiction claims and HMAC; assert client-supplied context headers and jurisdiction query parameters are removed; and assert missing service/key configuration and inactive registry records never reach either the service or tenant UserDO. Run the focused `front-door.test.ts` through Fleet.

---

## 2026-12-12T12-30-58Z Update: hosted world-session bridge

The next source-only slice adds a narrow front-door route for the existing Rust world-session paths: WebSocket `GET /ws/world`, HTTPS fallback `POST|DELETE /id/session/{id}`, and SSE `GET /id/session/{id}/stream`. The Worker must authenticate the bearer through `front-door-auth.ts`, verify the central binding and active account, and use the registry jurisdiction (or the caller record when no tenant row exists) before minting `id-world-caller+jwt` and forwarding to an optional `WORLD_SESSION_SERVICE` binding.

The bridge strips the caller bearer, all caller-supplied binding/jurisdiction/context headers, and jurisdiction/caller identity query parameters; it adds only the server-minted `x-id-world-caller-context`. Missing service binding or caller-context configuration returns a generic fail-closed 503. The local-only `wrangler.toml` gains no production binding or secret, and no deployment/provisioning occurs in this slice. The Rust consumer remains responsible for verifying the header before `SessionIo` receives the caller jurisdiction; the partition guard remains fail-closed until that adapter is wired.

Verified when: front-door integration tests prove both WebSocket and HTTPS fallback requests reach the fake Rust service only after active-caller checks, the forwarded token's HMAC and claims match the authoritative binding/jurisdiction, spoofed identity headers/query values are removed, and an absent service/context configuration fails before any namespace fallback. Run the focused hosted-worker test through Fleet.
