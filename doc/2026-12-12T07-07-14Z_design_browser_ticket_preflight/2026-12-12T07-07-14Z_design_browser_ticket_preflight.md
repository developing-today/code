# Browser ticket-join preflight contract

Issue #22017 asks for an optional browser WASM join that explains its capability and performance differences from native before connecting through signed-release verification. This record scopes the first implementation slice to a tested preflight model; it does not claim to implement browser transport or a working browser join.

## Evidence and decision

- Native `id join <ticket>` adapts the self-contained ticket to `world join --invitation` and its release-verification path (`pkgs/id/crates/id-cli/src/cli/world.rs`, `pkgs/id/crates/id-cli/src/commands/world.rs`). The native world session uses Iroh QUIC (`pkgs/id/book/research/research-transports.md`).
- The existing browser world presenter is server-authoritative and connects through WebSocket (`pkgs/id/web/src/world.ts`, `pkgs/id/web/src/collab.ts`). It is not a browser implementation of the native Iroh ticket join.
- No browser-side Iroh/WebTransport ticket join exists in the inspected `pkgs/id` code. Therefore this first slice must report browser ticket transport as unavailable rather than imply it can join or silently fall back to a different authority.
- No comparable native-versus-browser ticket-join performance measurements exist in the inspected source. The preflight must say performance is unmeasured; it must not invent timings or infer that WASM is slower.

**Decided:** Model native ticket join as available, browser WASM ticket join as not yet available, and comparative performance as unmeasured. Keep this preflight pure and side-effect-free: it cannot parse away signed-release checks, dial a host, or choose a fallback.

**Why:** The native and browser paths have different transports and authority boundaries, while the issue explicitly requires disclosure before connecting. A false equivalence or silent server-side fallback would mislead users.

**Undo:** A later browser transport PR can change the browser capability state only after it supplies a browser-compatible transport and end-to-end signed-release verification; a later measurement PR can replace `unmeasured` only with a reproducible comparison and command.

## First slice and verification

The first PR adds a deterministic, pure capability summary and tests its exact status and disclosure text. It does not render the summary or connect; those are follow-up work. Observable result: `bun run vitest run src/world-ticket-preflight.test.ts` reports that native join is available, browser WASM join is unavailable, comparative performance is unmeasured, and the preflight cannot initiate a connection. The oracle is the explicit capability contract above, not a mocked transport.

## Change log

- 2026-12-12: Initial preflight contract and first-slice scope for #22017.

---

## 2026-12-12T07-42-00Z Update: Pure capability model landed in the PR branch

The first slice now returns a frozen status object with exact native and browser transport disclosures, an explicit `unmeasured` performance state, and `mayConnect: false`. The Vitest oracle asserts every field. It is intentionally not rendered or connected to the world page; presentation and browser transport remain follow-up slices.
