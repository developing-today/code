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
