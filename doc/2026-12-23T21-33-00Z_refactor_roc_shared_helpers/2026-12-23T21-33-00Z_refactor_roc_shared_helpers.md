# Move helpers copied across ID apps into shared Roc packages

## Intent

Apps under `pkgs/id/apps` copied the same small helpers into each game and
tool: a seeded sampler, a key-tape save format, completion records, JSON
readers with fallbacks, and byte and text helpers. Each copy had to be
re-proven app by app, and fixes did not travel. The goal is one audited
version of each helper in a shared package, with the copies removed, and no
change in any app's behaviour.

## Method

1. Put the helper in the package that already owns its subject: `id-rng`
   for streams, the new `id-midway-kit` for tapes and records, and the
   roc-world `RocJson` and `RocText` modules for JSON and text.
2. Rewrite an app only where its copy matches the canonical text exactly, so
   the shared function is the same function. A copy that differs in any way,
   or that a file also uses as a value, stays and is noted on its issue.
3. Keep every golden test unchanged, and prove the move in a remote run:
   `roc check` and `roc test` for each touched package, and for games the
   program, stdio and web builds and the Midway web/plaza/stdio playthrough.

**Verified when:** each migration PR's remote run passes with the touched
apps' tests unchanged, and the census below no longer lists the moved
helpers.

## Done (2026-12-23)

| Shared function                                                                     | Replaced                                      | PRs                    |
| ----------------------------------------------------------------------------------- | --------------------------------------------- | ---------------------- |
| `Rng.park_miller_draw`                                                              | 24 Midway games' balanced Park–Miller sampler | #29528, #29560         |
| `Rng.step`                                                                          | 46 files' xorshift64 step                     | #29590, #29594         |
| `Tape.write`, `Tape.read`, `Tape.play`, `Tape.replay`                               | 24 games' key-tape save and restore           | #29533, #29552         |
| `Record.completion`                                                                 | 26 games' completion record                   | #29533, #29552, #29583 |
| `RocJson.get_string_or`, `get_bool_or`, `get_array_or`, `as_string_or`, `encode_or` | about 70 files' JSON readers                  | #29565, #29596         |
| `RocJson.get_u64_or`                                                                | 25 apps' number reader                        | #29572                 |
| `RocText.text_of`, `RocText.trim`, `RocText.lowercase`                              | about 140 files' byte and text helpers        | #29576, #29579, #29596 |

Two failures on main were fixed on the way: the Midway controls test (a
`Tick` touch key, #29523) and the Checklist help-text test (#29565).

## What is still copied

Run `python3 -I scripts/roc_helper_census.py` from `pkgs/id` for the live
list. At the time of writing:

| Definition     | Copies | Lines |
| -------------- | ------ | ----- |
| `init`         | 107    | 2     |
| `view`         | 107    | 3     |
| `update`       | 97     | 7     |
| `panel`        | 67     | 2     |
| `layout`       | 63     | 2     |
| `indices`      | 38     | 2     |
| `seq_into`     | 29     | 5     |
| `parse_u64_or` | 27     | 11    |
| `level`        | 24     | 2     |
| `range`        | 24     | 2     |
| `sample`       | 24     | 5     |
| `log`          | 22     | 2     |
| `digits`       | 21     | 14    |
| `play`         | 20     | 2     |
| `trim_start`   | 20     | 5     |

`init`, `view`, `update`, `panel` and `layout` are per-app adapter
entry points that name the app's own module or constants, so they are
generated shape rather than shared logic. `parse_u64_or` and `digits`
come in several variants with different length limits (#29561). `indices`,
`range` and `seq_into` are one-line list builders with no shared home yet;
adding a list module to roc-world would give them one. Open follow-ups are on
#25992, #26099, #29525, #29534, #29561 and #29574.

---

## 2026-12-23T22-45-00Z Update: RocList and a guard against pasted-back copies

- #29602 added `RocList.indices` and `RocList.range` to roc-world (exported
  from `package.roc` only, like `Viewer`) and moved 51 app files onto them.
- #29608 moved the last 18 copies of `bytes_to_str`, `lower` and `range`
  that were also passed as function values or called inside string
  interpolations, and added `scripts/roc_shared_helper_guard.py` to
  `roc-test.sh`. The guard fails when an app file contains the exact text of
  one of the 12 moved helpers and names the shared function to call.
- The two packages left on the guard's allowlist (Lora Link Budget and
  Metronome Tap Tempo) now have the `lib` alias and use `RocList.range`, so
  the allowlist is empty.

---

## 2026-12-24T01-30-00Z Update: number readers, quoting, hashing and line escapes

- #29617 moved 29 `seq_into` copies onto `RocList.indices`, 19 byte-level
  `trim_ascii` groups onto `RocText.trim` and 13 more Park–Miller sampler
  variants onto `Rng.park_miller_draw`.
- #29623 moved 18 games' `json_quote` onto `JsonText.quote` (from `id-json`)
  and fixed an id-economy expect that matched the wrong error tag.
- #29626 added `RocText.canonical_u64` (digits only, no leading zero, within
  U64) for 16 games' save and argument numbers, and `roc-test.sh` now runs
  the RocText, RocGrid, Ui and Line expects.
- #29628 added `RocText.digits_u64_or(text, max_digits, fallback)` and moved
  41 apps' `parse_u64_or` readers onto it, keeping each app's 12- or 19-digit
  limit. Loops that had no limit now return the fallback past 19 digits
  instead of overflowing.
- #29631 moved 11 card and commit-reveal apps onto `id-hash`'s `Sha256`,
  removing about 1,100 lines of copied SHA-256.
- #29633 added `RocText.escape_line` and `unescape_line` for the `%XX`
  field escaping 11 calculator apps used in their saved state.

The guard now refuses 22 known helper texts. Variants that differ in
behaviour (space-trimming number readers, other escape rules, apps with
non-standard record shapes) stay in their apps until someone decides which
behaviour is right.

---

## 2026-12-24T03-00-00Z Update: JSON fields, list and word helpers, checks and Workspace

- #29636 added `RocList.replace_at` and `RocText.split_first_word` and moved
  68 apps' `set_at`, `put_at`, `ascii_lower` and `split_first_word` copies.
- #29640 added `RocJson.get_or_null` and `RocJson.from_strings` and moved 64
  apps' `field`, `string_field`, `bool_field`, `arr_field` and `json_strings`
  readers onto them, matching each reader by shape rather than exact text.
- #29647 and #29666 added `scripts/roc-check-apps.sh`, run nightly by
  `id-roc-game.yml` with `--tests`: every `apps/*/*/main.roc` must pass
  `roc check` and every app package must pass `roc test`. It found
  Hnefatafl and Hex Tactics broken on main. A package that fails is rerun
  once with `--no-cache`, because JWT Inspect fails on a warm cache (#29667).
- #29672, #29674 and #29675 grew `id-utility-kit` for the 22 utility
  calculators (#29671): `Workspace.encode_lines` and `decode_lines` for the
  `ws1` save, `WorkspaceCommands` for `export`, `history`, `presets`, `undo`
  and `redo`, and `Workspace.is_pristine` and `is_single_calculation`.
  `WorkspaceCommands` has no type annotations so that Roc infers it for any
  model with `workspace`, `ok`, `message` and `extra_lines`; the pinned
  nightly does not parse an open-record annotation.

Families whose commands show results differently (a `mode` view, or the
text in `message`) are left until someone decides which presentation to
keep.

---

## 2026-12-24T07-00-00Z Update: numbers, padding, cards and the guard

- #29687 added `RocJson.get_number_u64_or` (any U64, read with
  `U64.from_str`) and moved 40 apps' `u64_field`, `num_field`, `json_u64_or`
  and `array_field` readers.
- #29691 and #29696 moved renamed copies (`rng_next`,
  `tail_after_first_space`, six `pad_right` spellings) onto `Rng.step`,
  `RocText.split_first_word` and `RocText.pad_right`; #29693 added
  `RocText.pad_left`, `pad_right` and `zero_pad` for 20 apps.
- #29698 added `Cards.draw_order` so ten card games, including the 32-,
  48- and Pinochle-deck ones, deal through id-cards; #29705 added
  `Cards.name_in` and `parse_in` so nine games read and write cards in their
  own letters.
- #29684 fixed a fresh copy of `indices` in Dice Notation Lab that the guard
  caught on main. The guard now knows 60 texts.

A copy that a script cannot see, because it is called only inside a string
interpolation, still shows up in the remote `roc check`, which is why every
batch is checked before it merges.

---

## 2026-12-24T12-00-00Z Update: adapters, commands, backups and the package sweep

- #29711 and #29732 added `Inspect.stdio` and `Inspect.stdio_resettable` to
  id-midway-kit. 109 games' stdio mains are now one line, and built binaries
  print byte-identical output.
- #29712 added `WorkspaceCommands.preset` for ten apps. #29714 added
  `WorkspaceLine` for seven apps that answer workspace commands in one
  `message` line.
- #29720 added id-graph's `Backup` module, the `id.backup/v2` manifest and
  digest that `idbundle_v2.rs` verifies, for six developer-tool apps.
- #29730 made the nightly `roc-check-apps.sh --tests` run every shared
  package's own suite. About 45 of the 76 suites ran in no CI before, and
  three were failing: id-interaction and id-runtime because their expects
  compared nominal types with `==` (now fixed), and id-sprites only for its
  generated gallery. The sweep now covers 1,489 entrypoints and 448 package
  suites.

---

## 2026-12-24T18-00-00Z Update: view modes, small rules and save formats

- #29738 added `WorkspaceModes`, the third command wording, for eight apps
  that switch a view `mode` as they answer.
- #29741 added `RocJson.get_digits_u64_or` and `Workspace.format_slot`, and
  moved 66 packages off copied JSON readers, slot lines and two-digit pads.
- #29744 added `Record.level_name` and `Tape.capped` for 30 Midway games.
- #29751 added `CommandLog` (`TAG:seed:count:commands` saves) for ten games,
  and #29763 added `HistorySave` (JSON seed, history and hash saves) for
  nine puzzles. id-midway-kit now depends on roc-world for both.
- The guard knows 68 texts. A census that renames local variables before
  comparing now finds no family of five or more apps above five lines,
  except `export_workspace` in five utility apps.

---

## 2026-12-24T23-00-00Z Update: the fourth command style, stdio saves and dispatch

- #29776 added `WorkspaceCommands.pin` and `compare` and
  `Workspace.current_entry` for eleven apps. #29785 added `WorkspaceView`,
  the fourth answering style, for five apps (about 860 lines).
- #29802 added `Inspect.stdio_full` for six games whose stdio adapter also
  shows and loads saves; 115 stdio mains now use an `Inspect` adapter.
- #29840 builds every Midway host without the Roc cache. The pinned nightly
  segfaults on warm rebuilds of Sonar Hunt's stdio binary, and a warm web
  build came out larger than a cold one (#29667). The same PR fixed
  `build-midway-test.sh`, broken since the size budget landed.
- #29845 added `Commands.dispatch` to id-app-kit; it is now the whole
  `update` of 32 one-calculation apps.

## 2026-12-24T06-12-00Z Update: rows, viewer apps, the seated table and board-game stdio

- #29848 and #29850 moved 26 more apps onto `Commands.dispatch` and
  `dispatch_rows`. #29855 added `Commands.route_event` for six
  host-driven viewer apps.
- #29859 added `Rng.park_miller_sample` for 24 games that kept only the
  next state and index of a draw.
- #29863 and #29871 added `WorkspaceModes.preset`, `preset_with` and
  `pin`, which take the app's own first step as a phrase, for eight apps.
- #29867 added `Panel.seated_table`, the whole view of six seated card games.
- #29877 made `roc-kit.py list` show unannotated kit functions by their
  parameters, and print each module's whole first sentence.
- #29893 added `Inspect.stdio_turns`, the line protocol of six two-seat
  board games' stdio mains. Their native binaries print byte-identical
  output to the old adapters.
- A census of main now finds no helper of two or more lines repeated across
  six or more apps. Web mains have two shapes and program mains three. A
  full remote sweep passes all 1,489 entrypoints and 448 package suites.

## 2026-12-24T06-55-00Z Update: saves, tape play, status adapters and the conventions chapter

- #29920 added `Tape.write_seed` and `replay_seed` for saves with no level
  digit, and moved seven more games' saves onto `Tape`. Of the games that
  still write their own header, 16 keep a format `Tape` can't express
  without changing saved text; #29534 lists them.
- #29933, #29939 and #29958 moved 30 games' hand-written byte folds onto
  `Tape.play`. The guard now refuses those folds, which brings it to 76
  helper texts.
- #29948 added `Inspect.stdio_status` for three live games. 124 stdio mains
  now use an `Inspect` adapter, each checked byte-identical against main.
- #29943 added the book chapter "Roc app conventions". It covers the app
  layout, the fixed web and program hosts, how to choose a stdio adapter,
  saves, records and the remote checks.

## 2026-12-24T07-56-00Z Update: host checks, terminal views and starter templates

- #29973 added `scripts/roc_app_host_shape.py` to `roc-test.sh`. Every web
  and program host must stay the four-line standard the conventions chapter
  describes.
- #29982 moved four more utility apps onto `Commands.dispatch`.
- #29989 added `Panel.table_text`, the terminal view of 19 table and board
  games.
- #29997 and #30003 added `roc-kit.py new --template game` and
  `--template tool`. They start a seeded game on `Rng`, `Tape` and `Record`,
  or a calculator on the workspace kit. A remote run built each for web,
  terminal and world.
- #29970 fixed id-color's new `invert` expects, which a full sweep of main
  caught.

## 2026-12-24T12-37-00Z Update: pointer input, quick checks and a board starter

- #30028 fixed id-semver and id-sync expects that compared values with no
  `==`, and the Midway controls test, after a full sweep of main caught
  them. The next sweep was green: 1,496 entrypoints and 449 suites.
- #30041 added `roc-check-apps.sh --changed REF`. It checks only the apps
  and packages a branch changed, and everything that imports them, through
  `scripts/roc_changed_scope.py`.
- #30207 added `Pointer.read` to `lib`. It reads a mouse or touch release
  once, and 29 board and puzzle games dropped their field-by-field copies.
  Games that already read pointers through `RocJson.get_*_or` with their
  own fallbacks are unchanged.
- #30214 added `roc-kit.py new --template board`, the packaged Lights Out
  game renamed. It is the first starter shaped like the 210 apps that are
  board or puzzle games.
