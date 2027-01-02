# contacts

A petname contact book, part of the everyday utility suite (#21554).

Every contact is keyed by an id key. The name you see is your own
**petname** for that key: it is unique in your book and always wins over
names other people suggest. Suggested names are kept beside it, marked as
someone else's, and a suggestion that matches your petname for a
different key is flagged as a clash, so a look-alike cannot borrow a
trusted name.

The app is pure (L1, `permissions = []`): it asks the host for nothing.
One `core/App.roc` drives every surface declared in `app.toml`
(`default_surface = "semantic"`, `line_mode = true`, `web/contacts-web.wasm`):
`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, and `roc-ssh`.

## Commands

| Line                                      | Effect                                                                                                                                                          |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `add <key> <petname>`                     | Add a contact. Keys are 16 to 128 letters and digits; petnames are 1 to 32 of `a-z 0-9 - _ .`, unique in the book.                                              |
| `rename <petname> <new>`                  | Change your name for a contact.                                                                                                                                 |
| `suggest <petname> <from> <name>`         | Record the name someone else uses for them (newest per person, eight kept). Warns on a clash.                                                                   |
| `who <key>`                               | The name to show for a key, with its verification state.                                                                                                        |
| `show <petname>`, `list`, `find <text>`   | Read the book. `find` is case-insensitive over names, key, email, phone, note and suggestions.                                                                  |
| `verify <petname> <fingerprint>`          | Mark verified when at least 8 leading characters typed from the other device match the key (dashes, spaces and colons ignored). `unverify <petname>` clears it. |
| `email`, `phone`, `note <petname> <text>` | Set a field; empty text clears it.                                                                                                                              |
| `remove <petname>`                        | Delete a contact.                                                                                                                                               |
| `export <petname>` / `export all`         | vCard 4.0 with `X-ID-KEY` and `X-ID-VERIFIED`. Download a `.vcf` in Launchpad, or copy the labeled text preview from a terminal.                                |
| `import`                                  | Paste vCard lines; `END:VCARD` adds the card, `cancel` stops.                                                                                                   |

## Import rules

- A card needs a valid `X-ID-KEY`; otherwise nothing is imported.
- For a key already in the book, your petname is kept, the card's `FN`
  and `NICKNAME` become suggestions, and non-empty email, phone and note
  replace yours.
- A new key takes the card's `FN` as its petname (lowercased, spaces to
  `-`), or `FN` plus the first six key characters if that name is taken.
- `X-ID-VERIFIED` in someone else's file is ignored: imported contacts
  start unverified.

## Arcade challenge

`play` (or `challenge`) starts a six-round campaign over a seeded
fictional book (mira, theo, priya, bob) — never your own contacts, which
play neither reads nor changes. Rounds escalate from recall (100 pts) to
the petname rules themselves: whose name is shown when someone suggests
another (150), fingerprint groups (200), clash warnings (250), the
eight-character verification minimum (300), and why an imported
verification claim is ignored (400). A streak adds +10 per link.

| Line            | Effect                                                         |
| --------------- | -------------------------------------------------------------- |
| `play`          | Start (or restart) the campaign.                               |
| `answer <text>` | Answer the round (`guess` works too). Three tries per round.   |
| `hint`          | One hint per round, costing 25 points from that round's award. |
| `next`          | Advance after a round is resolved.                             |
| `quit`          | Leave the challenge; the book is exactly as it was.            |

Exhausting a round's tries costs one of three lives and reveals the
answer; `DANGER` warns on the last try or last life. Finish round six
with a life left to win, graded S/A/B/C/D by score (a clean sweep scores
1550, grade S); lose the last life and the campaign ends at once. While
a challenge is live the views show the button row
`[Play] [Answer] [Hint] [Next] [Quit]`; while it is off, the tool, its
views and its snapshot are byte-identical to before.

## State

`snapshot` writes the book as JSON; `restore` re-checks every contact the
way `add` does, so a damaged snapshot cannot bring in a duplicate key or
petname. A live or finished challenge rides along in a `challenge`
object; a legacy snapshot without one restores with the challenge off,
and an inactive challenge writes no such object.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "contacts"`, `name = "Contacts"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/contacts"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/contacts-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 51 inline `expect` tests)
- **Build & test (repo root):** `nix develop ./pkgs/id --command roc test pkgs/id/apps/contacts/core/main.roc`, `nix develop ./pkgs/id --command bash pkgs/id/apps/contacts/program/build.sh` (`program/contacts.wasm`), `nix develop ./pkgs/id --command bash pkgs/id/apps/contacts/web/build.sh` (`web/contacts-web.wasm`), and `nix develop ./pkgs/id --command bash pkgs/id/apps/contacts/stdio/build.sh` (`stdio/contacts-stdio`); manifest census check: `python3 -I pkgs/id/scripts/roc_app_census.py --check --app contacts`

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:95-105`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:95-105`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:107-116`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: [`core/App.roc`](core/App.roc) exports the
  8-field `program` record (`core/App.roc:95-105`: `init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) with `wants = |_model| "{}"` (`core/App.roc:988-989`),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`) per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (verified by 51 inline `expect` tests in `core/App.roc`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
