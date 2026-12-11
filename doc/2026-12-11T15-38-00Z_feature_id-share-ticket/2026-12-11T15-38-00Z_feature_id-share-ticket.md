# Top-level `id share` ticket adapter (#22017)

Lane code-g, 2026-12-11. This bounded slice complements the top-level `id join` entry point; it does not complete the hosting epic.

## Intent and design

Expose `id share NODE --name NAME --world WORLD` with admin authorization from `--admin-token` or `ID_WORLD_ADMIN_TOKEN`. A dedicated `ShareTicketArgs` requires a named world rather than falling back to the host's default. It offers role, duration, uses, repeatable address hints, direct-only transport and a QR SVG path. It does not expose raw capability output, identity/release overrides or a redundant `--share` switch.

An explicit adapter populates every `WorldInviteArgs` field and sets `share: true`. Main dispatch invokes the existing `WorldCommand::Invite` handler. World-name validation, authorization, expiry/use bounds, signed-release verification, one-use-by-default issuance and canonical ticket/QR payload generation remain in that handler. QR output remains private and create-only. No wire/protocol changes or fallback issuance paths are introduced. Unsupported world-state builds reject the command exactly as for `join`/`world`.

Custom Debug redacts the admin token, including when nested inside `Command`. The parser rejects unknown arguments and extra identity/transport forms; `--qr-svg` needs no `--share` because share is intrinsic.

## Verified when

The agreed seams are the public Clap parser, its explicit adapter to the existing invite command, and existing signed invitation validation/output tests. First push a generic parser test that compiles without the new type and fails remotely on missing `share`; only then dispatch implementation validation. Parser tests establish required inputs, unknown/conflicting option rejection, option preservation and Debug redaction. Existing invitation tests establish ticket/QR encoding, bounds and private create-only output. Root default and no-default checks establish exhaustive feature-gated dispatch. No local builds/tests.

README and book CLI inventories must include the new entry point. Book counts are derived by the existing live Clap oracle, not assumed from previous prose. No new dependencies.

## References

- Issue #22017; parent direct claim comment 7625526384.
- [Join adapter design](../2026-12-11T13-52-48Z_feature_id-join-ticket/2026-12-11T13-52-48Z_feature_id-join-ticket.md).
- `crates/id-cli/src/cli/world.rs`, `crates/id-cli/src/commands/world.rs`, `src/main.rs`.
- Prior public Atlas lookup query `01a26592-eebe-7e64-baf3-fdefc146453b` (shareable ceiling) disclosed no hits; live source is the authority.
