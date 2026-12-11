# `id join <ticket>`

## Request and intent

The next bounded slice of #22017 is a short participant command that accepts the canonical `id://ticket/<base32>` invitation emitted by `id world invite --share`, without requiring users to spell `id world join --invitation`. It should use the existing release-verified invitation join path and fail closed when the caller supplies conflicting identity or capability inputs.

This slice does not implement browser/WASM joining, QR scanning, relay/NAT diagnosis, offline-host queuing, or the rest of #22017's acceptance.

## Initial approach

Add a top-level `id join <ticket>` command whose sole argument is the invitation ticket. Reuse the existing world-join invitation flow rather than duplicating ticket decoding, publisher/release verification, or refusal behavior. Keep `id world join` unchanged for compatibility. Unknown flags and identity overrides must be rejected by Clap rather than silently ignored. Ticket decoding and canonical-envelope validation remain the existing invitation decoder's responsibility; its compatibility with legacy `idworld:invite:v1:` invitations is unchanged.

Connection and UX flags are intentionally not part of this first command surface; the ticket join uses the existing default connection behavior. A future slice can add an option only with a separately specified compatibility contract.

## Acceptance and evidence

Verified when:

- `id join <canonical-ticket>` parses as the new public command and reaches the same release-verified invitation behavior as the existing `id world join --invitation` path;
- malformed/non-canonical tickets and conflicting identity/capability arguments fail closed;
- the existing `id world join` interface and its signed-release verification remain unchanged;
- focused `id-cli` tests establish the parser and delegation behavior, and the relevant test command passes remotely.

The test oracle is the existing CLI parser and invitation verification contract: a canonical ticket is accepted as an invitation; non-canonical or conflicting input is rejected; the legacy command remains parse-compatible. Remote runner output will be linked from the implementation PR.

## Verification scope and command-count correction

The format-only string in parser tests is not a valid canonical envelope. A separate test now encodes a real `WorldInvitation`, parses the top-level command, converts via the same adapter as main, decodes it with the existing decoder, and retains the existing publisher-mismatch assertions. The sandbox refusal test exercises `cmd_world` with that adapter on a consumed canonical invitation and checks no receipt or bearer disclosure.

Remote run [48807532165](https://github.com/dezren39/fleet/actions/runs/48807532165) at `56448d6c839e` compiled the parser tests: 175 passed, and only the new live-count guard failed because Clap counted **45 top-level commands and 185 leaves**, exposing the book's stale 176-leaf total. The book now names the non-web profile explicitly. The guard excludes the web-only `login serve` leaf under either feature selection, so enabling `web` cannot create false drift. A corrected run is required; the failed run did not execute its subsequent `&&`-chained checks.

## Change log

- 2026-12-11T13:52:48Z — initial scope and design recorded before implementation (lane code-g; #22017).

---

## 2026-12-11T14-02-16Z Clarification: safe join options

Keep the one-ticket form, while accepting the existing invitation flow's non-identity options: `--addr` (repeatable), `--no-relay`, `--after`, `--command-mode`, `--json` (still requires command mode), and `--receipt`. This preserves direct-connection and interactive-use choices without changing what the ticket authorizes. Do not accept `NODE`, `--capability`, `--module-hash`, `--release-identity`, `--via ssh`, `--ssh-host-key`, or a separate `--world`: the ticket owns node, capability, signed-release identity, transport, and world. Clap must reject those overrides as unknown arguments rather than ignore them. This narrows the previous initial-plan statement that all connection/UX options would be deferred; the supported list above is the explicit contract.
