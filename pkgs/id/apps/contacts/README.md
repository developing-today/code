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
| `export <petname>` / `export all`         | vCard 4.0 with `X-ID-KEY` and `X-ID-VERIFIED`.                                                                                                                  |
| `import`                                  | Paste vCard lines; `END:VCARD` adds the card, `cancel` stops.                                                                                                   |
| `challenge`                               | Start the arcade quiz (below). `challenge off` stops it.                                                                                                        |
| `answer <1-4>` / bare `1`-`4`             | Answer the live challenge round (bare digits only while a challenge is live).                                                                                   |
| `hint`                                    | Reveal a hint for the current round, −25 points, once per round.                                                                                                |
| `next`                                    | Only when a challenge is finished: a harder level after a win, a retry after a loss.                                                                            |

## Arcade challenge

`challenge` starts a 6-round multiple-choice quiz over the rules above,
escalating: whose name wins, the clash warning, the verify fingerprint
length, the imported verified flag being ignored, the petname charset
(and the reserved `all`), and finally a duplicate-key import merge.
You have 3 lives (the prompt warns `DANGER last life!` on the last one);
a correct answer scores 100 plus 25 per current streak, a wrong one
costs a life and the streak, and `hint` costs 25 once per round.
Finish round 6 with a life left and at least the goal score (600 on
level 1) to `WIN`; run out of lives or miss the goal to `LOSE`. Either
way you get a grade (S/A/B/C/D/F). `next` then starts a harder level
(goal +75, capped at 900) after a win or retries the same level after
a loss; `challenge off` returns to the book. The semantic view shows a
`[Challenge] [Hint] [Next] [Help]` button row. Challenge state is one
`game` string in the model (`""` when idle), carried in snapshots;
older snapshots without it restore to idle.

## Import rules

- A card needs a valid `X-ID-KEY`; otherwise nothing is imported.
- For a key already in the book, your petname is kept, the card's `FN`
  and `NICKNAME` become suggestions, and non-empty email, phone and note
  replace yours.
- A new key takes the card's `FN` as its petname (lowercased, spaces to
  `-`), or `FN` plus the first six key characters if that name is taken.
- `X-ID-VERIFIED` in someone else's file is ignored: imported contacts
  start unverified.

## State

`snapshot` writes the book as JSON, including the challenge `game`
string; `restore` re-checks every contact the way `add` does, so a
damaged snapshot cannot bring in a duplicate key or petname, and a
missing or malformed `game` restores to idle (`""`).

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "contacts"`, `name = "Contacts"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/contacts"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/contacts-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 52 inline `expect` tests)
- **Build & test:** `roc test apps/contacts/core/main.roc`, `program/build.sh` (`program/contacts.wasm`), `web/build.sh` (`web/contacts-web.wasm`), and `stdio/build.sh` (`stdio/contacts-stdio`)
