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

---

## 2026-12-11T15-57-00Z Update: Red evidence and implementation

The generic public-parser test at `c66c9247fdf16e1f081790f63a851cdaf501f9a0` compiled remotely and failed exactly on `InvalidSubcommand(share)` (0 passed, 1 failed), establishing the pre-fix behavior: [Fleet run 48815951358](https://github.com/dezren39/fleet/actions/runs/48815951358), terminal failure as expected.

Implementation commit `285f89b29913ed1bc6d018d49910b14690bdbd5d` adds the explicit adapter/main dispatch and parser, conversion, Debug, strict-option, environment-contract and property tests. A loopback host test exercises successful signed-release share issuance and private create-only QR output, and refuses issuance without an active signed release. The existing handler remains the sole issuer and verifier path; its share branch closes the invite stream and opens a fresh verifier session so one-use capabilities are not weakened. Parser/count measurement [run 48818583016](https://github.com/dezren39/fleet/actions/runs/48818583016) compiled and ran 182 parser tests successfully, including the new cases, and measured **46 top-level / 186 leaf commands**. The run failed only because the five live-checked book files still carried 45/185; all five are now synced from that measurement. The initial signed-invitation run [48819391846](https://github.com/dezren39/fleet/actions/runs/48819391846) exposed that the host closes the admin invite stream before the new guest capability's release-verification query; it failed at the verifier query. The implementation now closes the admin session and verifies on a fresh session, while preserving the requested one-use default. The focused loopback signed/unsigned + private QR test then passed on [run 48834644303](https://github.com/dezren39/fleet/actions/runs/48834644303). The comprehensive final-code run [48839473141](https://github.com/dezren39/fleet/actions/runs/48839473141) succeeded: CLI parser/book suite 183 passed with live 46/186 counts; invitation refusal suite 3 passed; QR writer suite 6 passed; `cargo check --locked -p id` and `cargo check --locked -p id --no-default-features` both passed. The run's source ref is `147cd5faf5d9f8273f79ea1aab260e30df7446ee`; subsequent `07569fed5df6` and `a689de2cdc69` commits only updated this evidence record.
